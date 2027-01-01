//! APP-15 §2.1: Tools › Database Design Report…, the dialog and the
//! report: HTML (an overview, a frameset, a navigation page and a detail
//! page per file, linked by FileMaker's anchors) or XML (UTF-16, a
//! summary and one `<file>_fmp12.xml` per file).
//!
//! ponytail: the report carries what BaseCraft reads of a file; the
//! options FileMaker lists that the spec does not detail (field option
//! attributes, privilege set options, layout and menu options, theme
//! styles) are left out of it. 🔸 The form of the script triggers, of the
//! data sources and of the opening layout in the XML is BaseCraft's: the
//! spec names the first two without their content.

// The browser build has no file system: the files are not written there.
#![cfg_attr(target_arch = "wasm32", allow(dead_code, unused_imports))]

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use eframe::egui;
use engine::Database;
use fmp12::schema::FieldKind;
use fmp12::scripts::Script;
use fmp12::triggers::Trigger;

use crate::wpf::{self, at};
use crate::{App, i18n};

fn l(fr: &'static str, en: &'static str) -> &'static str {
    if i18n::french() { fr } else { en }
}

/// « Inclure au rapport » (§2.1.1, the seven items read; 🔸 the rest of
/// the list), all checked at first.
pub const INCLUDE: [(&str, &str); 7] = [
    ("Accès au fichier", "File Access"),
    ("Comptes", "Accounts"),
    ("Fonctions", "Custom Functions"),
    ("Jeux de menus personnalisés", "Custom Menu Sets"),
    ("Liens", "Relationships"),
    ("Listes de valeurs", "Value Lists"),
    ("Menus personnalisés", "Custom Menus"),
];
const FILE_ACCESS: usize = 0;
const ACCOUNTS: usize = 1;
const FUNCTIONS: usize = 2;
const MENU_SETS: usize = 3;
const RELATIONSHIPS: usize = 4;
const VALUE_LISTS: usize = 5;
const MENUS: usize = 6;

/// The dialog's state (§2.1.1).
pub struct Dialog {
    /// The open files with full access.
    pub files: Vec<Listed>,
    pub include: [bool; 7],
    pub xml: bool,
    pub auto_open: bool,
}

/// A line of « Fichiers disponibles »: which open file
/// ([`crate::windows::State::file`]), its name, checked.
pub struct Listed {
    pub file: u64,
    pub name: String,
    pub on: bool,
}

/// One file of the report.
pub struct Model<'a> {
    /// The file name without its extension (`R5`).
    pub name: String,
    /// Its folder, ending with the separator.
    pub folder: String,
    pub db: &'a Database,
    /// The layouts with their objects (folders left out).
    pub layouts: &'a [fmp12::layouts::Layout],
    pub scripts: &'a [Script],
    /// The file as saved, for the clipboard forms of objects and steps.
    pub bytes: Vec<u8>,
    pub extended: Vec<fmp12::security::ExtendedPrivilege>,
    pub menus: BTreeMap<u32, fmstore::menus::Menu>,
    pub sets: BTreeMap<u32, fmstore::menus::MenuSet>,
    pub sources: BTreeMap<u32, fmstore::occurrences::DataSource>,
}

/// What the report holds, and how.
pub struct Options {
    pub include: [bool; 7],
    pub fr: bool,
    /// Creation date and time, as the system shows them.
    pub date: String,
    pub time: String,
}

fn h(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// A file name in a link: percent-encoded (`#`, `?` and `%` would cut it,
/// an apostrophe would end the frameset's JavaScript string).
fn url(name: &str) -> String {
    name.bytes().fold(String::new(), |mut s, b| {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            s.push(char::from(b));
        } else {
            let _ = write!(s, "%{b:02X}");
        }
        s
    })
}

/// An XML attribute value.
fn a(s: &str) -> String {
    h(s).replace('\n', "&#10;").replace('\r', "&#13;")
}

const DOCTYPE: &str = "<!DOCTYPE HTML PUBLIC \"-//W3C//DTD HTML 4.01 Transitional//EN\" \"http://www.w3.org/TR/html4/loose.dtd\">";

/// BaseCraft's own style sheet (FileMaker's is not reproduced).
const CSS: &str = "body { font-family: sans-serif; font-size: 10pt; }\n\
table { border-collapse: collapse; margin-bottom: 12px; }\n\
th, td { border: 1px solid #bbb; padding: 2px 6px; text-align: left; vertical-align: top; }\n\
th { background: #e6e6e6; }\n\
.nav a { display: block; }\n\
.group { font-weight: bold; margin-top: 6px; }\n";

fn title(fr: bool) -> &'static str {
    // BaseCraft's name where FileMaker's is (never another product's).
    if fr {
        "Rapport Sur La Structure Des Bases De Données BaseCraft"
    } else {
        "BaseCraft Database Design Report"
    }
}

fn page(title: &str, body: &str) -> String {
    format!(
        "{DOCTYPE}\n<html>\n<head>\n<meta http-equiv=\"Content-Type\" content=\"text/html; charset=UTF-8\">\n<title>{}</title>\n<link rel=\"stylesheet\" type=\"text/css\" href=\"Styles.css\">\n</head>\n<body>\n{body}</body>\n</html>\n",
        h(title)
    )
}

/// The section anchors of the navigation (§2.1.2), with their entries;
/// `None`: an unlinked group title. The index of [`INCLUDE`] that turns
/// the entry off, if any.
const NAV: [(&str, &str, &str, Option<usize>); 17] = [
    (
        "valFileOptionOverviewSectionAnchor_",
        "Options de présentation/fichier",
        "Overview/File Options",
        None,
    ),
    ("valTablesSectionAnchor_", "Tables", "Tables", None),
    ("valFieldsSectionAnchor_", "Rubriques", "Fields", None),
    (
        "valBaseDirectoriesSectionAnchor_",
        "Répertoires de base",
        "Base Directories",
        None,
    ),
    ("", "Liens", "Relationships", Some(RELATIONSHIPS)),
    (
        "valRelationshipsSectionAnchor_",
        "Occurrences de tables",
        "Table Occurrences",
        Some(RELATIONSHIPS),
    ),
    (
        "valDetailsSectionAnchor_",
        "Détails",
        "Details",
        Some(RELATIONSHIPS),
    ),
    ("valLayoutsSectionAnchor_", "Modèles", "Layouts", None),
    (
        "valValueListsSectionAnchor_",
        "Listes de valeurs",
        "Value Lists",
        Some(VALUE_LISTS),
    ),
    ("valScriptsSectionAnchor_", "Scripts", "Scripts", None),
    ("", "Sécurité", "Security", None),
    (
        "valAccountsSectionAnchor_",
        "Comptes",
        "Accounts",
        Some(ACCOUNTS),
    ),
    (
        "valPrivilegeSetsSectionAnchor_",
        "Ensembles d'autorisations d'accès",
        "Privilege Sets",
        None,
    ),
    (
        "valExtendedPrivilegesSectionAnchor_",
        "Autorisations étendues",
        "Extended Privileges",
        None,
    ),
    (
        "valFileAccessSectionAnchor_",
        "Accès aux fichiers",
        "File Access",
        Some(FILE_ACCESS),
    ),
    (
        "valCustomMenuSetsSectionAnchor_",
        "Jeux de menus personnalisés",
        "Custom Menu Sets",
        Some(MENU_SETS),
    ),
    (
        "valCustomMenusSectionAnchor_",
        "Menus personnalisés",
        "Custom Menus",
        Some(MENUS),
    ),
];

impl Model<'_> {
    /// The file's default menu set (SCH-08 §2.4).
    fn default_set(&self, fr: bool) -> String {
        let id = fmstore::menus::read_default_set(&self.bytes).ok();
        self.set_name(id, fr)
    }
    fn set_name(&self, id: Option<u32>, fr: bool) -> String {
        match id.and_then(|id| self.sets.get(&id)) {
            Some(s) if !s.standard => s.name.clone(),
            _ if fr => "[Menus standard]".into(),
            _ => "[Standard Menus]".into(),
        }
    }

    /// The file's default theme (LAY-04 §2.8).
    fn default_theme(&self) -> &str {
        let id = fmstore::themes::default_theme(&self.bytes).ok().flatten();
        let t = self.db.themes.iter().find(|t| Some(t.number) == id);
        t.or(self.db.themes.first()).map_or("", |t| t.name.as_str())
    }

    fn layouts(&self) -> impl Iterator<Item = &fmp12::layouts::Layout> {
        self.layouts.iter().filter(|l| l.table_occurrence != 0)
    }
    fn scripts(&self) -> impl Iterator<Item = &Script> {
        self.scripts
            .iter()
            .filter(|s| !s.is_folder() && !s.is_separator())
    }
    fn functions(&self) -> usize {
        self.db
            .custom_functions
            .list
            .iter()
            .filter(|f| f.kind == fmp12::custom_functions::Kind::Function)
            .count()
    }
    fn occ_name(&self, to: u32) -> String {
        self.db
            .occurrences
            .iter()
            .find(|o| o.id == to)
            .map_or_else(|| to.to_string(), |o| o.name.clone())
    }
    fn base_of(&self, to: u32) -> Option<u32> {
        self.db.table_of(to).map(|t| t.id)
    }
    fn field_name(&self, to: u32, f: u32) -> String {
        self.db
            .table_of(to)
            .and_then(|t| t.field(f))
            .map_or_else(|| f.to_string(), |f| f.name.clone())
    }
    /// The file occurrence `to`'s table is in. 🔸 A data source whose path
    /// is a variable: its name.
    fn file_of(&self, to: u32) -> String {
        let o = self.db.occurrences.iter().find(|o| o.id == to);
        let source = o.map_or(0, |o| o.source());
        if source == 0 {
            return format!("{}.fmp12", self.name);
        }
        let Some(s) = self.sources.get(&source) else {
            return String::new();
        };
        match s.paths.iter().find(|p| !p.is_variable()) {
            Some(p) if p.name.to_lowercase().ends_with(".fmp12") => p.name.clone(),
            Some(p) => format!("{}.fmp12", p.name),
            None => s.name.clone(),
        }
    }
    /// The (table, field) of each (occurrence, field) of `refs`.
    fn used(&self, refs: Vec<(u32, u32)>) -> BTreeSet<(u32, u32)> {
        let table = |(to, f)| Some((self.base_of(to)?, f));
        refs.into_iter().filter_map(table).collect()
    }
    /// The fields on a layout: its field objects, and its texts' merge
    /// fields and layout calculations.
    fn layout_fields(&self, l: &fmp12::layouts::Layout) -> BTreeSet<(u32, u32)> {
        let mut refs = Vec::new();
        for o in &l.objects {
            refs.extend(o.field.map(|(to, f, _)| ((to & 0xFFF) as u32, f as u32)));
            fmstore::merge::scan(o.text.as_deref().unwrap_or_default(), |open, inner| {
                refs.extend(fmp12::layouts::merge_ref(inner).filter(|_| open == '<'));
                None
            });
            for c in &o.text_calcs {
                refs.extend(fmp12::calc::fields(c).unwrap_or_default());
            }
        }
        self.used(refs)
    }
    /// The fields the steps of `s` name (`stored`: the same script as
    /// stored): targets, calculations, sorts, find requests, import and
    /// export orders. Not those quoted in a text or a comment.
    fn script_fields(
        &self,
        s: &Script,
        stored: Option<&fmstore::scripts::ScriptEntry>,
    ) -> BTreeSet<(u32, u32)> {
        use fmstore::scripts::{FieldRef, ObjRef, decode_ref};
        let mut refs = Vec::new();
        let at = |occurrence: u32, field: u32| {
            let f = fmp12::scripts::FieldRef::from(FieldRef { occurrence, field });
            (f.to, f.field)
        };
        let target = |r: Option<ObjRef>| match r {
            Some(ObjRef::Field(f)) => Some(at(f.occurrence, f.field)),
            _ => None,
        };
        for st in stored.iter().flat_map(|s| &s.steps) {
            refs.extend(target(st.reference));
            for p in st.parts.values() {
                if let Some(c) = &p.calc {
                    refs.extend(fmp12::calc::fields(&c.source).unwrap_or_default());
                }
                // A custom dialog's second and third input fields.
                let k10 = p.k10.as_deref().and_then(|b| b.first_chunk::<10>());
                refs.extend(k10.and_then(|b| target(decode_ref(b).ok()?.0)));
            }
            for e in st.sort.iter().flatten() {
                refs.push(at(e.occ, e.field));
                refs.extend(e.summary.map(|(o, f)| at(o, f)));
            }
            for (f, _) in st.requests.iter().flatten().flat_map(|q| &q.criteria) {
                refs.push(at(f.occurrence, f.field));
            }
        }
        for st in &s.steps {
            if let Some(i) = script::io::import_spec(&st.raw_params) {
                // 1: a column that is not imported.
                refs.extend(i.map.iter().filter(|m| m.1 != 1).map(|m| (i.to, m.0)));
            }
            if let Some(e) = script::io::export_spec(&st.raw_params) {
                refs.extend(e.fields);
                refs.extend(e.group_by.iter().map(|g| (g.0, g.1)));
            }
        }
        self.used(refs)
    }
    fn file_options(&self) -> fmstore::file_options::FileOptions {
        let o = fmp12::triggers::file_options(&self.bytes);
        o.ok().flatten().unwrap_or_default()
    }
    /// A calculation in the application's language (§2.1.3) and the
    /// active locale's decimal separator.
    fn calc(&self, src: &str, fr: bool) -> String {
        let s = calc::parser::localize(src, self.db.active_locale());
        if fr { crate::fr_names::display(&s) } else { s }
    }
    /// A step's text, its calculations as [`Model::calc`] shows them.
    fn step(&self, st: &fmp12::scripts::Step, n: &script::text::Names<'_>, fr: bool) -> String {
        script::text::step_text_with(st, n, fr, &|c| {
            if fr { crate::fr_names::display(&c) } else { c }
        })
    }
    fn names(&self) -> script::text::Names<'_> {
        script::text::Names {
            db: self.db,
            scripts: self.scripts,
        }
    }
    /// The overview counts, in the overview's column order, with the
    /// anchor each links to (`""`: the frameset alone).
    fn counts(&self) -> [(usize, &'static str); 12] {
        let d = self.db;
        [
            (d.tables.len(), "valTablesSectionAnchor_"),
            (d.relationships.len(), "valRelationshipsSectionAnchor_"),
            (self.layouts().count(), "valLayoutsSectionAnchor_"),
            (d.value_lists.len(), "valValueListsSectionAnchor_"),
            (self.scripts().count(), "valScriptsSectionAnchor_"),
            (d.accounts.len(), "valAccountsSectionAnchor_"),
            (d.privilege_sets.len(), "valPrivilegeSetsSectionAnchor_"),
            (self.extended.len(), "valExtendedPrivilegesSectionAnchor_"),
            // 🔸 no section anchor given for these two.
            (self.functions(), ""),
            (self.sources.len(), ""),
            (self.sets.len(), "valCustomMenuSetsSectionAnchor_"),
            (self.menus.len(), "valCustomMenusSectionAnchor_"),
        ]
    }
}

// ------------------------------------------------------------------ HTML

/// The HTML report saved as `<stem>.html`: (path relative to the folder,
/// content) of every file written (§2.1.2, D02).
pub fn html(stem: &str, models: &[Model<'_>], o: &Options) -> Vec<(String, Vec<u8>)> {
    let fr = o.fr;
    let fe = |f: &'static str, e: &'static str| if fr { f } else { e };
    let mut out = Vec::new();
    let mut b = String::new();
    let _ = writeln!(b, "<h1>{}</h1>", h(title(fr)));
    let _ = writeln!(
        b,
        "<p>{} {} {} {}</p>",
        fe("Rapport créé :", "Report created:"),
        h(&o.date),
        fe("à", "at"),
        h(&o.time)
    );
    let _ = writeln!(
        b,
        "<h2>{}</h2>",
        fe("Présentation du rapport", "Report Overview")
    );
    b += "<table>\n<tr>";
    for (fr_, en) in [
        ("Nom du fichier", "File Name"),
        ("Tables", "Tables"),
        ("Liens", "Relationships"),
        ("Modèles", "Layouts"),
        ("Listes de valeurs", "Value Lists"),
        ("Scripts", "Scripts"),
        ("Comptes", "Accounts"),
        ("Ensembles d'autorisations d'accès", "Privilege Sets"),
        ("Autorisations étendues", "Extended Privileges"),
        ("Fonctions personnalisées", "Custom Functions"),
        ("Sources de données", "Data Sources"),
        ("Jeux de menus personnalisés", "Custom Menu Sets"),
        ("Menus personnalisés", "Custom Menus"),
    ] {
        let _ = write!(b, "<th>{}</th>", h(fe(fr_, en)));
    }
    b += "</tr>\n";
    for m in models {
        let index = format!("./{}_ddr/index.html", url(&m.name));
        let _ = write!(
            b,
            "<tr><td><a href=\"{}\">{}.fmp12</a></td>",
            h(&index),
            h(&m.name)
        );
        for (n, anchor) in m.counts() {
            let href = if anchor.is_empty() {
                index.clone()
            } else {
                format!("{index}?{anchor}")
            };
            let _ = write!(b, "<td><a href=\"{}\">{n}</a></td>", h(&href));
        }
        b += "</tr>\n";
    }
    b += "</table>\n";
    out.push((format!("{stem}.html"), page(title(fr), &b).into_bytes()));
    out.push(("Styles.css".into(), CSS.as_bytes().to_vec()));
    for m in models {
        let dir = format!("{}_ddr", m.name);
        let f = &m.name;
        // The frameset opens the detail page at the anchor after `?`.
        let frameset = format!(
            "{DOCTYPE}\n<html>\n<head>\n<meta http-equiv=\"Content-Type\" content=\"text/html; charset=UTF-8\">\n<title>{}</title>\n<script type=\"text/javascript\">\nvar a = location.search.substring(1);\ndocument.write('<frameset cols=\"150,*\"><frame src=\"{n}_n.html\" name=\"nav\"><frame src=\"{n}.html' + (a ? '#' + a : '') + '\" name=\"main\"></frameset>');\n</script>\n</head>\n<noscript><frameset cols=\"150,*\"><frame src=\"{n}_n.html\" name=\"nav\"><frame src=\"{n}.html\" name=\"main\"></frameset></noscript>\n</html>\n",
            h(title(fr)),
            n = url(f)
        );
        out.push((format!("{dir}/index.html"), frameset.into_bytes()));
        let mut nav = format!(
            "<div class=\"nav\">\n<a href=\"../{}.html\" target=\"_top\">{}</a>\n",
            url(stem),
            fe("Retour à la présentation", "Back to Overview")
        );
        for (anchor, fr_, en, inc) in NAV {
            if inc.is_some_and(|i| !o.include[i]) {
                continue;
            }
            if anchor.is_empty() {
                let _ = writeln!(nav, "<div class=\"group\">{}</div>", h(fe(fr_, en)));
            } else {
                let _ = writeln!(
                    nav,
                    "<a href=\"{}.html#{anchor}\" target=\"main\">{}</a>",
                    url(f),
                    h(fe(fr_, en))
                );
            }
        }
        nav += "</div>\n";
        out.push((
            format!("{dir}/{f}_n.html"),
            page(title(fr), &nav).into_bytes(),
        ));
        out.push((
            format!("{dir}/{f}.html"),
            page("", &detail(m, o)).into_bytes(),
        ));
        out.push((format!("{dir}/Styles.css"), CSS.as_bytes().to_vec()));
    }
    out
}

fn anchor(name: &str) -> String {
    format!("<a name=\"{}\"></a>", h(name))
}

fn table(b: &mut String, head: &[&str], rows: &[Vec<String>]) {
    b.push_str("<table>\n<tr>");
    for c in head {
        let _ = write!(b, "<th>{}</th>", h(c));
    }
    b.push_str("</tr>\n");
    for r in rows {
        b.push_str("<tr>");
        for c in r {
            let _ = write!(b, "<td>{c}</td>");
        }
        b.push_str("</tr>\n");
    }
    b.push_str("</table>\n");
}

fn yes(b: bool, fr: bool) -> String {
    match (b, fr) {
        (true, true) => "Oui",
        (false, true) => "Non",
        (true, false) => "Yes",
        (false, false) => "No",
    }
    .into()
}

/// A layout object's anchor (§2.1.2): its type and bounds, 7 decimals.
pub fn object_anchor(ty: &str, b: &fmp12::layouts::Bounds) -> String {
    format!(
        "{ty}{:.7}{:.7}{:.7}{:.7}LayoutObjectAnchor_",
        b.top, b.left, b.bottom, b.right
    )
}

fn rel_name(m: &Model<'_>, r: &fmp12::graph::Relationship) -> String {
    format!("{}={}", m.occ_name(r.left), m.occ_name(r.right))
}

fn op(o: fmp12::graph::JoinOp) -> &'static str {
    use fmp12::graph::JoinOp::*;
    match o {
        Equal => "=",
        NotEqual => "≠",
        Less => "<",
        LessOrEqual => "≤",
        Greater => ">",
        GreaterOrEqual => "≥",
        Cartesian => "×",
        Unknown(_) => "?",
    }
}

/// Whether a layout object belongs to a group of « Objets de modèle ».
type ObjTest = dyn Fn(&fmp12::layouts::LayoutObject) -> bool;

/// The detail page of one file (§2.1.2), every section in one page.
fn detail(m: &Model<'_>, o: &Options) -> String {
    let fr = o.fr;
    let fe = |f: &'static str, e: &'static str| if fr { f } else { e };
    let inc = |i: usize| o.include[i];
    let db = m.db;
    let mut b = String::new();
    // 1. The file overview.
    b += &anchor("valFileOptionOverviewSectionAnchor_");
    let _ = writeln!(b, "<h2>{}</h2>", fe("Présentation", "Overview"));
    let c = m.counts();
    let rows: Vec<Vec<String>> = [
        (fe("Tables", "Tables"), c[0].0.to_string()),
        (fe("Liens", "Relationships"), c[1].0.to_string()),
        (fe("Modèles", "Layouts"), c[2].0.to_string()),
        (fe("Scripts", "Scripts"), c[4].0.to_string()),
        (fe("Listes de valeurs", "Value Lists"), c[3].0.to_string()),
        (
            fe("Fonctions personnalisées", "Custom Functions"),
            c[8].0.to_string(),
        ),
        (fe("Comptes", "Accounts"), c[5].0.to_string()),
        (
            fe("Ensembles d'autorisations d'accès", "Privilege Sets"),
            c[6].0.to_string(),
        ),
        (
            fe("Autorisations étendues", "Extended Privileges"),
            c[7].0.to_string(),
        ),
        (fe("Accès aux fichiers", "File Access"), "0 / 0".into()),
        (
            fe("Sources de données FileMaker", "FileMaker Data Sources"),
            c[9].0.to_string(),
        ),
        (
            fe("Sources de données ODBC", "ODBC Data Sources"),
            "0".into(),
        ),
        (
            fe("Jeux de menus personnalisés", "Custom Menu Sets"),
            c[10].0.to_string(),
        ),
        (
            fe("Menus personnalisés", "Custom Menus"),
            c[11].0.to_string(),
        ),
    ]
    .into_iter()
    .map(|(k, v)| vec![h(k), v])
    .collect();
    table(
        &mut b,
        &[fe("Élément", "Item"), fe("Nombre", "Count")],
        &rows,
    );
    let _ = writeln!(b, "<h3>{}</h3>", fe("Options de fichier", "File Options"));
    let names = m.names();
    let opts = m.file_options();
    let mut rows = vec![
        vec![
            h(fe(
                "Jeu de menus personnalisés par défaut",
                "Default custom menu set",
            )),
            h(&m.default_set(fr)),
        ],
        vec![
            h(fe("Thème par défaut", "Default theme")),
            h(m.default_theme()),
        ],
        vec![
            h(fe("Version minimale autorisée", "Minimum allowed version")),
            "12.0".into(),
        ],
        vec![
            h(fe(
                "Masquer toutes les barres d'outils",
                "Hide all toolbars",
            )),
            yes(opts.flags.hide_toolbars, fr),
        ],
    ];
    if let Some(id) = opts.open_layout {
        rows.push(vec![
            h(fe("Activer le modèle", "Switch to layout")),
            format!(
                "<a href=\"#{id}LayoutAnchor_\">{}</a>",
                h(&names.layout(id))
            ),
        ]);
    }
    for t in fmp12::triggers::file_triggers(&opts) {
        rows.push(vec![
            h(&event(t.event, fr)),
            format!(
                "<a href=\"#{}ScriptAnchor_\">{}</a>",
                t.script,
                h(&names.script(t.script))
            ),
        ]);
    }
    table(
        &mut b,
        &[fe("Option", "Option"), fe("Valeur", "Value")],
        &rows,
    );
    // 2. Tables, then fields.
    b += &anchor("valTablesSectionAnchor_");
    let _ = writeln!(b, "<h2>{}</h2>", fe("Tables", "Tables"));
    let rows: Vec<Vec<String>> = db
        .tables
        .iter()
        .map(|x| {
            let occ: Vec<String> = db
                .occurrences
                .iter()
                .filter(|o| o.base_table == x.id)
                .map(|o| h(&o.name))
                .collect();
            vec![
                format!("{}{}", anchor(&format!("{}TableAnchor_", x.id)), h(&x.name)),
                x.fields.len().to_string(),
                x.records.len().to_string(),
                occ.join("<br>"),
            ]
        })
        .collect();
    table(
        &mut b,
        &[
            fe("Nom de table", "Table Name"),
            fe("Rubriques", "Fields"),
            fe("Enregistrements", "Records"),
            fe("Occurrences", "Occurrences"),
        ],
        &rows,
    );
    b += &anchor("valFieldsSectionAnchor_");
    let _ = writeln!(b, "<h2>{}</h2>", fe("Rubriques", "Fields"));
    let stored = fmstore::scripts::read_scripts(&m.bytes).unwrap_or_default();
    let in_scripts: Vec<_> = m
        .scripts()
        .map(|s| (s, m.script_fields(s, stored.get(&s.id))))
        .collect();
    let on_layouts: Vec<_> = m.layouts().map(|l| (l, m.layout_fields(l))).collect();
    for x in &db.tables {
        let _ = writeln!(
            b,
            "<h3>{} {} - {} {}</h3>",
            fe("Nom de table :", "Table Name:"),
            h(&x.name),
            x.fields.len(),
            fe("Rubriques", "Fields")
        );
        let rows: Vec<Vec<String>> = x
            .fields
            .iter()
            .map(|f| {
                let mine = |to: u32, id: u32| id == f.id && m.base_of(to) == Some(x.id);
                let layouts: Vec<String> = on_layouts
                    .iter()
                    .filter(|(_, used)| used.contains(&(x.id, f.id)))
                    .map(|(l, _)| format!("<a href=\"#{}LayoutAnchor_\">{}</a>", l.id, h(&l.name)))
                    .collect();
                let rels: Vec<String> = db
                    .relationships
                    .iter()
                    .filter(|r| {
                        r.predicates
                            .iter()
                            .any(|p| mine(r.left, p.left_field) || mine(r.right, p.right_field))
                    })
                    .map(|r| {
                        let n = rel_name(m, r);
                        format!("<a href=\"#{}RelationshipAnchor_\">{}</a>", h(&n), h(&n))
                    })
                    .collect();
                let scripts: Vec<String> = in_scripts
                    .iter()
                    .filter(|(_, used)| used.contains(&(x.id, f.id)))
                    .map(|(s, _)| format!("<a href=\"#{}ScriptAnchor_\">{}</a>", s.id, h(&s.name)))
                    .collect();
                let lists: Vec<String> = db
                    .value_lists
                    .iter()
                    .filter(|v| match &v.source {
                        fmp12::valuelists::Source::Field {
                            to, field, second, ..
                        } => mine(*to, *field) || second.is_some_and(|(t2, f2)| mine(t2, f2)),
                        _ => false,
                    })
                    .map(|v| format!("<a href=\"#{}VLAnchor_\">{}</a>", v.id, h(&v.name)))
                    .collect();
                vec![
                    format!("{}{}", anchor(&format!("{}FieldAnchor_", f.id)), h(&f.name)),
                    h(&field_type(f, fr)),
                    field_options(m, f, fr)
                        .iter()
                        .map(|s| h(s))
                        .collect::<Vec<_>>()
                        .join("<br>"),
                    h(&f.def.comment),
                    layouts.join("<br>"),
                    rels.join("<br>"),
                    scripts.join("<br>"),
                    lists.join("<br>"),
                ]
            })
            .collect();
        table(
            &mut b,
            &[
                fe("Nom de rubrique", "Field Name"),
                fe("Type", "Type"),
                fe("Options", "Options"),
                fe("Commentaires", "Comments"),
                fe("Sur les modèles", "On Layouts"),
                fe("Dans les liens", "In Relationships"),
                fe("Dans les scripts", "In Scripts"),
                fe("Dans les listes de valeurs", "In Value Lists"),
            ],
            &rows,
        );
    }
    // 3. Base directories, relationships.
    b += &anchor("valBaseDirectoriesSectionAnchor_");
    let _ = writeln!(
        b,
        "<h2>{}</h2>",
        fe("Répertoires de base", "Base Directories")
    );
    table(&mut b, &[fe("Chemin", "Path")], &[vec![h(&db.base_folder)]]);
    if inc(RELATIONSHIPS) {
        b += &anchor("valRelationshipsSectionAnchor_");
        let _ = writeln!(
            b,
            "<h2>{}</h2>",
            fe("Occurrences de tables", "Table Occurrences")
        );
        let rows: Vec<Vec<String>> = db
            .occurrences
            .iter()
            .map(|o| {
                let base = db.table(o.base_table).map_or("", |x| x.name.as_str());
                vec![h(&o.name), h(base), h(&m.file_of(o.id))]
            })
            .collect();
        table(
            &mut b,
            &[
                fe("Occurrence de table", "Table Occurrence"),
                fe("Table source", "Source Table"),
                fe("Fichier", "File"),
            ],
            &rows,
        );
        b += &anchor("valDetailsSectionAnchor_");
        let _ = writeln!(b, "<h2>{}</h2>", fe("Détails", "Details"));
        for r in &db.relationships {
            let n = rel_name(m, r);
            b += &anchor(&format!("{n}RelationshipAnchor_"));
            let _ = writeln!(b, "<h3>{} {}</h3>", fe("Lien :", "Relationship:"), h(&n));
            let side = |to: u32| {
                let base = m
                    .base_of(to)
                    .and_then(|id| db.table(id))
                    .map_or("", |x| x.name.as_str());
                vec![h(&m.occ_name(to)), h(base), h(&m.file_of(to))]
            };
            table(
                &mut b,
                &[
                    fe("Occurrence de table", "Table Occurrence"),
                    fe("Table source", "Source Table"),
                    fe("Fichier", "File"),
                ],
                &[side(r.left), side(r.right)],
            );
            let rows: Vec<Vec<String>> = r
                .predicates
                .iter()
                .map(|p| {
                    vec![
                        h(&format!(
                            "{}::{}",
                            m.occ_name(r.left),
                            m.field_name(r.left, p.left_field)
                        )),
                        h(op(p.op)),
                        h(&format!(
                            "{}::{}",
                            m.occ_name(r.right),
                            m.field_name(r.right, p.right_field)
                        )),
                    ]
                })
                .collect();
            table(&mut b, &["", "", ""], &rows);
            let rows = vec![
                vec![
                    h(fe(
                        "Autoriser la création d'enregistrements via ce lien",
                        "Allow creation of records via this relationship",
                    )),
                    yes(r.left_cascade_create(), fr),
                    yes(r.right_cascade_create(), fr),
                ],
                vec![
                    h(fe(
                        "Supprimer les enregistrements liés lors de la suppression d'un enregistrement",
                        "Delete related records when a record is deleted",
                    )),
                    yes(r.left_cascade_delete(), fr),
                    yes(r.right_cascade_delete(), fr),
                ],
                vec![
                    h(fe("Trier des enregistrements", "Sort records")),
                    yes(!r.left_sort.is_empty(), fr),
                    yes(!r.right_sort.is_empty(), fr),
                ],
            ];
            table(
                &mut b,
                &[
                    fe("Options", "Options"),
                    &h(&m.occ_name(r.left)),
                    &h(&m.occ_name(r.right)),
                ],
                &rows,
            );
        }
    }
    // 4. Layouts.
    b += &anchor("valLayoutsSectionAnchor_");
    let _ = writeln!(b, "<h2>{}</h2>", fe("Modèles", "Layouts"));
    for x in m.layouts() {
        let _ = writeln!(
            b,
            "{}<a href=\"#{}LayoutAnchor_\">{}</a><br>",
            anchor(&format!("{}LayoutAnchor_toc", x.id)),
            x.id,
            h(&x.name)
        );
    }
    for x in m.layouts() {
        b += &anchor(&format!("{}LayoutAnchor_", x.id));
        let _ = writeln!(b, "<h3>{} {}</h3>", fe("Modèle :", "Layout:"), h(&x.name));
        let to = (x.table_occurrence & 0xFFF) as u32;
        table(
            &mut b,
            &[
                fe("Hiérarchie des modèles", "Layout Hierarchy"),
                fe("Table", "Table"),
            ],
            &[vec![h(&x.name), h(&m.occ_name(to))]],
        );
        let _ = writeln!(b, "<p>{}</p>", fe("Objets de modèle :", "Layout Objects:"));
        use fmp12::layouts::kind;
        let groups: [(&str, &str, &ObjTest); 4] = [
            ("Rubriques normales", "Normal Fields", &|o| {
                o.kind == kind::FIELD
            }),
            ("Rubriques de fusion", "Merge Fields", &|o| {
                o.kind == kind::TEXT && o.text.as_deref().is_some_and(|s| s.contains("<<"))
            }),
            ("Objets texte", "Text Objects", &|o| {
                o.kind == kind::TEXT && !o.text.as_deref().is_some_and(|s| s.contains("<<"))
            }),
            ("Objets graphiques", "Graphic Objects", &|o| {
                o.kind != kind::TEXT && o.kind != kind::FIELD
            }),
        ];
        for (gf, ge, is) in groups {
            let objs: Vec<&fmp12::layouts::LayoutObject> =
                x.objects.iter().filter(|o| is(o)).collect();
            if objs.is_empty() {
                continue;
            }
            let rows: Vec<Vec<String>> = objs
                .iter()
                .map(|o| {
                    let what = match (o.kind, o.field) {
                        (kind::FIELD, Some((to, f, _))) => {
                            let to = (to & 0xFFF) as u32;
                            format!("{}::{}", m.occ_name(to), m.field_name(to, f as u32))
                        }
                        _ => db.merge_names(o.text.as_deref().unwrap_or_default(), to),
                    };
                    let mark = match o.kind {
                        kind::FIELD => anchor(&object_anchor("Field", &o.bounds)),
                        kind::TEXT => anchor(&object_anchor("Text", &o.bounds)),
                        _ => String::new(),
                    };
                    let bd = &o.bounds;
                    vec![
                        format!("{mark}{}", h(&what)),
                        format!("{}, {}, {}, {}", bd.top, bd.left, bd.bottom, bd.right),
                    ]
                })
                .collect();
            let _ = writeln!(b, "<h4>{}</h4>", h(fe(gf, ge)));
            table(
                &mut b,
                &[fe("Objet", "Object"), fe("Coordonnées", "Bounds")],
                &rows,
            );
        }
    }
    // 5. Value lists, scripts, security, menus, themes.
    if inc(VALUE_LISTS) {
        b += &anchor("valValueListsSectionAnchor_");
        let _ = writeln!(b, "<h2>{}</h2>", fe("Listes de valeurs", "Value Lists"));
        let rows: Vec<Vec<String>> = db
            .value_lists
            .iter()
            .map(|v| {
                let src = match &v.source {
                    fmp12::valuelists::Source::Custom(s) => s.replace('\r', "\n"),
                    fmp12::valuelists::Source::Field { to, field, .. } => {
                        format!("{}::{}", m.occ_name(*to), m.field_name(*to, *field))
                    }
                    _ => String::new(),
                };
                vec![
                    format!("{}{}", anchor(&format!("{}VLAnchor_", v.id)), h(&v.name)),
                    h(&src).replace('\n', "<br>"),
                ]
            })
            .collect();
        table(&mut b, &[fe("Nom", "Name"), fe("Source", "Source")], &rows);
    }
    b += &anchor("valScriptsSectionAnchor_");
    let _ = writeln!(b, "<h2>{}</h2>", fe("Scripts", "Scripts"));
    for s in m.scripts() {
        let _ = writeln!(
            b,
            "{}<a href=\"#{}ScriptAnchor_\">{}</a><br>",
            anchor(&format!("{}ScriptAnchor_toc", s.id)),
            s.id,
            h(&s.name)
        );
    }
    for s in m.scripts() {
        b += &anchor(&format!("{}ScriptAnchor_", s.id));
        let _ = writeln!(b, "<h3>{} {}</h3>", fe("Script :", "Script:"), h(&s.name));
        let ind = script::text::indents(&s.steps);
        let rows: Vec<Vec<String>> = s
            .steps
            .iter()
            .zip(ind)
            .map(|(st, i)| {
                let line = m.step(st, &names, fr);
                vec![format!(
                    "{}{}",
                    "&nbsp;&nbsp;&nbsp;&nbsp;".repeat(i),
                    h(&line)
                )]
            })
            .collect();
        table(&mut b, &[fe("Étapes de script", "Script Steps")], &rows);
    }
    let set_name = |id: u32| {
        db.privilege_sets
            .iter()
            .find(|p| p.id == id)
            .map_or(String::new(), |p| p.name.clone())
    };
    if inc(ACCOUNTS) {
        b += &anchor("valAccountsSectionAnchor_");
        let _ = writeln!(b, "<h2>{}</h2>", fe("Comptes", "Accounts"));
        let rows: Vec<Vec<String>> = db
            .accounts
            .iter()
            .map(|x| {
                vec![
                    format!(
                        "{}{}",
                        anchor(&format!("{}AccountAnchor_", x.id)),
                        h(&x.name)
                    ),
                    yes(x.active, fr),
                    format!(
                        "<a href=\"#{}PrivilegeSetAnchor_\">{}</a>",
                        x.privilege_set,
                        h(&set_name(x.privilege_set))
                    ),
                    h(&x.description),
                ]
            })
            .collect();
        table(
            &mut b,
            &[
                fe("Nom du compte", "Account Name"),
                fe("Actif", "Active"),
                fe("Ensemble d'autorisations", "Privilege Set"),
                fe("Description", "Description"),
            ],
            &rows,
        );
    }
    b += &anchor("valPrivilegeSetsSectionAnchor_");
    let _ = writeln!(
        b,
        "<h2>{}</h2>",
        fe("Ensembles d'autorisations d'accès", "Privilege Sets")
    );
    let rows: Vec<Vec<String>> = db
        .privilege_sets
        .iter()
        .map(|p| {
            vec![
                format!(
                    "{}{}",
                    anchor(&format!("{}PrivilegeSetAnchor_", p.id)),
                    h(&p.name)
                ),
                h(&p.description),
            ]
        })
        .collect();
    table(
        &mut b,
        &[fe("Nom", "Name"), fe("Description", "Description")],
        &rows,
    );
    b += &anchor("valExtendedPrivilegesSectionAnchor_");
    let _ = writeln!(
        b,
        "<h2>{}</h2>",
        fe("Autorisations étendues", "Extended Privileges")
    );
    let rows: Vec<Vec<String>> = m
        .extended
        .iter()
        .map(|e| {
            let sets: Vec<String> = e.sets.iter().map(|s| h(&set_name(*s))).collect();
            vec![
                format!(
                    "{}{}",
                    anchor(&format!("{}ExtendedPrivilegeAnchor_", e.id)),
                    h(&e.keyword)
                ),
                h(&e.description),
                sets.join("<br>"),
            ]
        })
        .collect();
    table(
        &mut b,
        &[
            fe("Mot-clé", "Keyword"),
            fe("Description", "Description"),
            fe("Ensembles d'autorisations", "Privilege Sets"),
        ],
        &rows,
    );
    if inc(FILE_ACCESS) {
        b += &anchor("valFileAccessSectionAnchor_");
        let _ = writeln!(b, "<h2>{}</h2>", fe("Accès aux fichiers", "File Access"));
        b += &anchor("valFileAccessInboundSectionAnchor_");
        let _ = writeln!(b, "<h3>{}</h3>", fe("Entrée", "Inbound"));
        table(&mut b, &[fe("Fichiers", "Files"), fe("Date", "Date")], &[]);
        b += &anchor("valFileAccessOutboundSectionAnchor_");
        let _ = writeln!(b, "<h3>{}</h3>", fe("Sortie", "Outbound"));
        table(&mut b, &[fe("Fichiers", "Files"), fe("Date", "Date")], &[]);
    }
    if inc(MENU_SETS) {
        b += &anchor("valCustomMenuSetsSectionAnchor_");
        let _ = writeln!(
            b,
            "<h2>{}</h2>",
            fe("Jeux de menus personnalisés", "Custom Menu Sets")
        );
        let rows: Vec<Vec<String>> = m
            .sets
            .values()
            .map(|s| {
                let menus: Vec<String> = s
                    .menus
                    .iter()
                    .filter_map(|id| m.menus.get(id))
                    .map(|x| format!("<a href=\"#{}CustomMenuAnchor_\">{}</a>", x.id, h(&x.name)))
                    .collect();
                vec![h(&s.name), menus.join("<br>")]
            })
            .collect();
        table(&mut b, &[fe("Nom", "Name"), fe("Menus", "Menus")], &rows);
    }
    if inc(MENUS) {
        b += &anchor("valCustomMenusSectionAnchor_");
        let _ = writeln!(b, "<h2>{}</h2>", fe("Menus personnalisés", "Custom Menus"));
        let rows: Vec<Vec<String>> = m
            .menus
            .values()
            .map(|x| {
                vec![
                    format!(
                        "{}{}",
                        anchor(&format!("{}CustomMenuAnchor_", x.id)),
                        h(&x.name)
                    ),
                    x.items.len().to_string(),
                    h(&x.comment),
                ]
            })
            .collect();
        table(
            &mut b,
            &[
                fe("Nom", "Name"),
                fe("Éléments", "Items"),
                fe("Commentaire", "Comment"),
            ],
            &rows,
        );
    }
    b += &anchor("valThemesSectionAnchor_");
    let _ = writeln!(b, "<h2>{}</h2>", fe("Thèmes", "Themes"));
    let rows: Vec<Vec<String>> = db.themes.iter().map(|x| vec![h(&x.name)]).collect();
    table(&mut b, &[fe("Nom", "Name")], &rows);
    b
}

/// A script trigger event's name in the application's language (§2.1.3).
fn event(e: u16, fr: bool) -> String {
    use fmp12::triggers::event as ev;
    match (e, fmp12::triggers::event_name(e)) {
        (ev::FIRST_WINDOW_OPEN, _) if fr => "SurOuverturePremiereFenetre",
        (ev::LAST_WINDOW_CLOSE, _) if fr => "SurFermetureDerniereFenetre",
        (ev::WINDOW_OPEN, _) if fr => "SurOuvertureFenetre",
        (ev::WINDOW_CLOSE, _) if fr => "SurFermetureFenetre",
        (ev::FILE_AVPLAYER_CHANGE, _) if fr => "SurModificationFichierAVPlayer",
        (ev::WINDOW_TRANSACTION, _) if fr => "SurTransactionFenetre",
        (_, Some(n)) => crate::layout_setup::t(n),
        (_, None) => return e.to_string(),
    }
    .into()
}

/// « Normal, Texte », « Calculé, Nombre » (§2.1.2).
fn field_type(f: &engine::Field, fr: bool) -> String {
    use fmp12::schema::DataType as D;
    let kind = match (f.kind, fr) {
        (FieldKind::Calculated, true) => "Calculé",
        (FieldKind::Calculated, false) => "Calculation",
        (FieldKind::Summary, true) => "Statistique",
        (FieldKind::Summary, false) => "Summary",
        (_, true) => "Normal",
        (_, false) => "Normal",
    };
    let ty = match (f.data_type, fr) {
        (D::Text, true) => "Texte",
        (D::Number, true) => "Nombre",
        (D::Date, true) => "Date",
        (D::Time, true) => "Heure",
        (D::Timestamp, true) => "Horodatage",
        (D::Container, true) => "Multimédia",
        (D::Text, false) => "Text",
        (D::Number, false) => "Number",
        (D::Date, false) => "Date",
        (D::Time, false) => "Time",
        (D::Timestamp, false) => "Timestamp",
        (D::Container, false) => "Container",
        (D::Unknown(_), _) => "?",
    };
    format!("{kind}, {ty}")
}

/// The options cell, in §2.1.2's order. ponytail: the index language is
/// left out (its names are not in the spec).
fn field_options(m: &Model<'_>, f: &engine::Field, fr: bool) -> Vec<String> {
    let fe = |a: &'static str, b: &'static str| if fr { a } else { b };
    // « TO ::field » in the HTML report's calculations.
    let calc = |s: &str| m.calc(s, fr).replace("::", " ::");
    let mut v = Vec::new();
    if let Some(c) = &f.calc {
        v.push(format!("{} {}", fe("Calcul :", "Calculation:"), calc(c)));
    }
    if let Some(c) = &f.auto_calc {
        v.push(format!(
            "{} {}",
            fe("Entrée automatique :", "Auto-enter:"),
            calc(c)
        ));
    } else if f.def.auto_serial() {
        v.push(format!(
            "{} {}",
            fe("Entrée automatique :", "Auto-enter:"),
            fe("Numéro de série", "Serial number")
        ));
    }
    if let Some(c) = &f.validation_calc {
        v.push(format!("{} {}", fe("Contrôle :", "Validation:"), calc(c)));
    }
    let reps = f.def.max_repetitions();
    if reps > 1 {
        v.push(format!(
            "{} {reps}",
            fe(
                "Autres options : Rubrique multivaluée :",
                "Other options: Repeating field:"
            )
        ));
    }
    if f.kind == FieldKind::Normal {
        use fmp12::schema::Indexing;
        let ix = match (f.def.indexing(), fr) {
            (Indexing::All, true) => "Toutes",
            (Indexing::Minimal, true) => "Minimale",
            (Indexing::None, true) => "Aucune",
            (Indexing::All, false) => "All",
            (Indexing::Minimal, false) => "Minimal",
            (Indexing::None, false) => "None",
        };
        v.push(format!("{} {ix}", fe("Indexation :", "Indexing:")));
    }
    v
}

// ------------------------------------------------------------------- XML

/// Text as UTF-16 little-endian with a byte order mark (§2.1.3).
pub fn utf16(s: &str) -> Vec<u8> {
    let mut v = vec![0xFF, 0xFE];
    for u in s.encode_utf16() {
        v.extend(u.to_le_bytes());
    }
    v
}

/// An XML document, one element per line, indented with tabs.
struct X {
    s: String,
    d: usize,
}

impl X {
    fn attrs(at: &[(&str, String)]) -> String {
        at.iter()
            .map(|(k, v)| format!(" {k}=\"{}\"", a(v)))
            .collect()
    }
    fn line(&mut self, s: &str) {
        self.s.push_str(&"\t".repeat(self.d));
        self.s.push_str(s);
        self.s.push('\n');
    }
    fn open(&mut self, tag: &str, at: &[(&str, String)]) {
        self.line(&format!("<{tag}{}>", Self::attrs(at)));
        self.d += 1;
    }
    fn close(&mut self, tag: &str) {
        self.d -= 1;
        self.line(&format!("</{tag}>"));
    }
    fn empty(&mut self, tag: &str, at: &[(&str, String)]) {
        self.line(&format!("<{tag}{}/>", Self::attrs(at)));
    }
    fn text(&mut self, tag: &str, at: &[(&str, String)], text: &str) {
        self.line(&format!("<{tag}{}>{}</{tag}>", Self::attrs(at), h(text)));
    }
    /// A calculation and its `DisplayCalculation` chunks.
    fn calc(&mut self, text: &str) {
        self.line(&format!(
            "<Calculation><![CDATA[{}]]></Calculation>",
            text.replace("]]>", "]]]]><![CDATA[>")
        ));
        self.open("DisplayCalculation", &[]);
        for (func, s) in chunks(text) {
            let ty = if func { "FunctionRef" } else { "NoRef" };
            self.text("Chunk", &[("type", ty.into())], &s);
        }
        self.close("DisplayCalculation");
    }
}

/// [`X::calc`]'s `DisplayCalculation` on one line.
fn display_calc(text: &str) -> String {
    let mut s = "<DisplayCalculation>".to_string();
    for (func, t) in chunks(text) {
        let ty = if func { "FunctionRef" } else { "NoRef" };
        let _ = write!(s, "<Chunk type=\"{ty}\">{}</Chunk>", h(&t));
    }
    s + "</DisplayCalculation>"
}

/// The clipboard form `src` of layout objects or of a step's options as
/// the report has it (§2.1.3): no indentation between the elements, the
/// texts and formulas untouched; each `Calculation` followed by its
/// `DisplayCalculation`; `at_end(key)` at the end of each `Object`.
fn clip_form(src: &str, at_end: impl Fn(&str) -> String) -> String {
    let mut out = String::with_capacity(src.len());
    let mut rest = src;
    // The formula of the `Calculation` being read; the objects open.
    let mut calc: Option<String> = None;
    let mut keys: Vec<&str> = Vec::new();
    // Just after an opening tag.
    let mut opened = false;
    while !rest.is_empty() {
        let upto = |end: &str| rest.find(end).map_or(rest.len(), |i| i + end.len());
        let n;
        if let Some(t) = rest.strip_prefix("<![CDATA[") {
            n = upto("]]>");
            if let Some(c) = &mut calc {
                c.push_str(t.split_once("]]>").map_or(t, |t| t.0));
            }
            out.push_str(&rest[..n]);
            opened = false;
        } else if rest.starts_with('<') {
            n = upto(">");
            let tag = &rest[..n];
            if tag == "</Object>" {
                out.push_str(&at_end(keys.pop().unwrap_or_default()));
            } else if tag.starts_with("<Object ") {
                let key = tag.split_once(" key=\"").and_then(|t| t.1.split_once('"'));
                keys.push(key.map_or("", |k| k.0));
            } else if tag == "<Calculation>" || tag.starts_with("<Calculation ") {
                calc = Some(String::new());
            }
            out.push_str(tag);
            if tag == "</Calculation>"
                && let Some(c) = calc.take()
            {
                out.push_str(&display_calc(&c));
            }
            opened = !tag.starts_with("</");
        } else {
            n = rest.find('<').unwrap_or(rest.len());
            let t = &rest[..n];
            // A white text alone in its element is a value.
            let value = opened && rest[n..].starts_with("</");
            let indent = !value && t.starts_with('\n') && t.trim().is_empty();
            out.push_str(if indent { "\n" } else { t });
        }
        rest = &rest[n..];
    }
    out
}

/// A calculation's text as chunks: function names (a name followed by
/// `(`, outside texts, comments and `${…}`, not an operator) and the rest
/// (🔸 the chunk types of field references: written as plain text).
pub fn chunks(s: &str) -> Vec<(bool, String)> {
    let mut out: Vec<(bool, String)> = Vec::new();
    let mut push = |func: bool, t: &str| match out.last_mut() {
        Some((false, last)) if !func => last.push_str(t),
        _ => out.push((func, t.to_string())),
    };
    let word = |c: char| c.is_alphanumeric() || c == '_';
    let mut i = 0;
    while i < s.len() {
        let rest = &s[i..];
        let c = rest.chars().next().unwrap_or(' ');
        let upto = |end: &str| {
            rest[2..]
                .find(end)
                .map_or(rest.len(), |n| 2 + n + end.len())
        };
        let plain = if c == '"' {
            let mut escaped = false;
            let end = rest[1..].find(|c| {
                let end = c == '"' && !escaped;
                escaped = c == '\\' && !escaped;
                end
            });
            end.map_or(rest.len(), |n| n + 2)
        } else if rest.starts_with("/*") {
            upto("*/")
        } else if rest.starts_with("//") {
            upto("\n")
        } else if rest.starts_with("${") {
            upto("}")
        } else {
            0
        };
        if plain > 0 {
            push(false, &rest[..plain]);
            i += plain;
        } else if word(c) {
            let n = rest.find(|c: char| !word(c)).unwrap_or(rest.len());
            let after = rest[n..].trim_start();
            let prev = s[..i].chars().next_back();
            let op = ["and", "or", "xor", "not"];
            let func = after.starts_with('(')
                && !matches!(prev, Some(':' | '$'))
                && !c.is_ascii_digit()
                && !op.iter().any(|o| rest[..n].eq_ignore_ascii_case(o));
            push(func, &rest[..n]);
            i += n;
        } else {
            push(false, &rest[..c.len_utf8()]);
            i += c.len_utf8();
        }
    }
    out
}

fn tf(b: bool) -> String {
    if b { "True" } else { "False" }.into()
}

/// The XML report saved as `<stem>.xml` (§2.1.3, D02b): the summary and
/// one detail file per file, side by side.
pub fn xml(stem: &str, models: &[Model<'_>], o: &Options) -> Vec<(String, Vec<u8>)> {
    let version = env!("CARGO_PKG_VERSION");
    let mut x = X {
        s: "<?xml version=\"1.0\"?>\n".into(),
        d: 0,
    };
    x.open(
        "FMPReport",
        &[
            ("creationTime", o.time.clone()),
            ("creationDate", o.date.clone()),
            ("type", "Summary".into()),
            ("version", version.into()),
        ],
    );
    for m in models {
        x.open(
            "File",
            &[
                ("link", format!(".//{}_fmp12.xml", m.name)),
                ("name", format!("{}.fmp12", m.name)),
                ("path", m.folder.clone()),
            ],
        );
        let c = m.counts();
        let n = |i: usize| vec![("count", c[i].0.to_string())];
        x.empty("BaseTables", &n(0));
        x.empty("Tables", &[("count", m.db.occurrences.len().to_string())]);
        x.empty("Relationships", &n(1));
        x.empty("Accounts", &n(5));
        x.empty("Privileges", &n(6));
        x.empty("ExtendedPrivileges", &n(7));
        x.empty("FileAccess", &[("count", "0".into())]);
        x.empty("Layouts", &n(2));
        x.empty("Scripts", &n(4));
        x.empty("ValueLists", &n(3));
        x.empty("CustomFunctions", &n(8));
        x.empty("FileReferences", &n(9));
        x.empty("CustomMenuSets", &n(10));
        x.empty("CustomMenus", &n(11));
        x.close("File");
    }
    x.close("FMPReport");
    let mut out = vec![(format!("{stem}.xml"), utf16(&x.s))];
    for m in models {
        out.push((
            format!("{}_fmp12.xml", m.name),
            utf16(&report_xml(stem, m, o, version)),
        ));
    }
    out
}

fn data_type(t: fmp12::schema::DataType) -> &'static str {
    use fmp12::schema::DataType as D;
    match t {
        D::Text => "Text",
        D::Number => "Number",
        D::Date => "Date",
        D::Time => "Time",
        D::Timestamp => "TimeStamp",
        D::Container => "Binary",
        D::Unknown(_) => "Unknown",
    }
}

/// One file's detail report: its catalogues in §2.1.3's order.
fn report_xml(stem: &str, m: &Model<'_>, o: &Options, version: &str) -> String {
    let fr = o.fr;
    let db = m.db;
    let inc = |i: usize| o.include[i];
    let mut x = X {
        s: "<?xml version=\"1.0\"?>\n".into(),
        d: 0,
    };
    x.open(
        "FMPReport",
        &[
            ("link", format!("{stem}.xml")),
            ("creationTime", o.time.clone()),
            ("creationDate", o.date.clone()),
            ("type", "Report".into()),
            ("version", version.into()),
        ],
    );
    x.open(
        "File",
        &[
            ("name", format!("{}.fmp12", m.name)),
            ("path", m.folder.clone()),
        ],
    );
    let file = fmp12::File::from_bytes(m.bytes.clone()).ok().map(|mut f| {
        f.set_external_tables(m.db.external_schema());
        f
    });
    let names = file
        .as_ref()
        .and_then(|f| fmp12::calc::FileNames::load(f).ok());
    // BaseTableCatalog.
    x.open("BaseTableCatalog", &[]);
    for t in &db.tables {
        x.open(
            "BaseTable",
            &[
                ("id", t.id.to_string()),
                ("records", t.records.len().to_string()),
                ("comment", String::new()),
                ("name", t.name.clone()),
            ],
        );
        x.open("FieldCatalog", &[]);
        for f in &t.fields {
            let kind = match f.kind {
                FieldKind::Calculated => "Calculated",
                FieldKind::Summary => "Summary",
                _ => "Normal",
            };
            x.open(
                "Field",
                &[
                    ("id", f.id.to_string()),
                    ("dataType", data_type(f.data_type).into()),
                    ("fieldType", kind.into()),
                    ("name", f.name.clone()),
                ],
            );
            x.text("Comment", &[], &f.def.comment);
            x.open("AutoEnter", &[]);
            if let Some(c) = &f.auto_calc {
                x.calc(&m.calc(c, fr));
            }
            x.close("AutoEnter");
            x.open("Validation", &[]);
            if let Some(c) = &f.validation_calc {
                x.calc(&m.calc(c, fr));
            }
            x.close("Validation");
            x.empty(
                "Storage",
                &[("maxRepetition", f.def.max_repetitions().to_string())],
            );
            x.empty("Annotation", &[]);
            x.empty("DisplayNames", &[]);
            if let Some(c) = &f.calc {
                x.calc(&m.calc(c, fr));
            }
            x.close("Field");
        }
        x.close("FieldCatalog");
        x.close("BaseTable");
    }
    x.close("BaseTableCatalog");
    x.open("BaseDirectoryCatalog", &[]);
    x.open("Options", &[]);
    x.empty("Thumbnails", &[]);
    x.close("Options");
    x.open("BaseDirectoryList", &[]);
    x.empty("BaseDirectory", &[("path", db.base_folder.clone())]);
    x.close("BaseDirectoryList");
    x.close("BaseDirectoryCatalog");
    // RelationshipGraph.
    x.open("RelationshipGraph", &[]);
    x.open("TableList", &[]);
    for t in &db.occurrences {
        let base = db.table(t.base_table).map_or("", |b| b.name.as_str());
        x.empty(
            "Table",
            &[
                ("id", (0x104000 | u64::from(t.id)).to_string()),
                (
                    "baseTableId",
                    fmp12::graph::native_id(t.base_table).to_string(),
                ),
                ("baseTable", base.into()),
                ("name", t.name.clone()),
            ],
        );
    }
    x.close("TableList");
    x.open("RelationshipList", &[]);
    if inc(RELATIONSHIPS) {
        for r in &db.relationships {
            x.open("Relationship", &[("id", r.id.to_string())]);
            for (tag, to, create, delete, sort) in [
                (
                    "LeftTable",
                    r.left,
                    r.left_cascade_create(),
                    r.left_cascade_delete(),
                    &r.left_sort,
                ),
                (
                    "RightTable",
                    r.right,
                    r.right_cascade_create(),
                    r.right_cascade_delete(),
                    &r.right_sort,
                ),
            ] {
                x.open(
                    tag,
                    &[
                        ("cascadeCreate", tf(create)),
                        ("cascadeDelete", tf(delete)),
                        ("name", m.occ_name(to)),
                    ],
                );
                x.open("SortList", &[]);
                for k in sort {
                    x.empty(
                        "Field",
                        &[
                            ("table", m.occ_name(k.to)),
                            ("id", k.field.to_string()),
                            ("name", m.field_name(k.to, k.field)),
                        ],
                    );
                }
                x.close("SortList");
                x.close(tag);
            }
            x.open("JoinPredicateList", &[]);
            for p in &r.predicates {
                // 🔸 only « Equal » was read; the others by their name.
                let ty = match p.op {
                    fmp12::graph::JoinOp::Equal => "Equal".to_string(),
                    o => format!("{o:?}"),
                };
                x.open("JoinPredicate", &[("type", ty)]);
                for (tag, to, f) in [
                    ("LeftField", r.left, p.left_field),
                    ("RightField", r.right, p.right_field),
                ] {
                    x.open(tag, &[]);
                    x.empty(
                        "Field",
                        &[
                            ("table", m.occ_name(to)),
                            ("id", f.to_string()),
                            ("name", m.field_name(to, f)),
                        ],
                    );
                    x.close(tag);
                }
                x.close("JoinPredicate");
            }
            x.close("JoinPredicateList");
            x.close("Relationship");
        }
    }
    x.close("RelationshipList");
    x.close("RelationshipGraph");
    // LayoutCatalog: the objects as on the clipboard, not indented.
    x.open("LayoutCatalog", &[]);
    let text = |src: &[u8]| match &names {
        Some(n) => m.calc(&script::xmlcopy::calc_text(src, n), fr),
        None => String::new(),
    };
    let copts = fmstore::xmlcopy::Options {
        calc_text: Some(&text),
        ..Default::default()
    };
    let sn = m.names();
    let triggers = file
        .as_ref()
        .and_then(|f| fmp12::triggers::triggers(f).ok());
    let triggers = triggers.unwrap_or_default();
    // `""` for none.
    let trigger_xml = |ts: &[Trigger]| {
        let mut s = String::new();
        for t in ts {
            use fmp12::triggers::mode;
            let mut at = vec![("id", t.event.to_string()), ("action", event(t.event, fr))];
            // A file trigger has no modes.
            if t.event < 200 {
                at.push(("browseMode", tf(t.modes & mode::BROWSE != 0)));
                at.push(("findMode", tf(t.modes & mode::FIND != 0)));
                at.push(("previewMode", tf(t.modes & mode::PREVIEW != 0)));
            }
            let script = [("id", t.script.to_string()), ("name", sn.script(t.script))];
            let _ = write!(
                s,
                "<ScriptTrigger{}><Script{}/>",
                X::attrs(&at),
                X::attrs(&script)
            );
            if let Some(p) = &t.parameter {
                let p = text(&p.0);
                let cdata = p.replace("]]>", "]]]]><![CDATA[>");
                let _ = write!(s, "<Calculation><![CDATA[{cdata}]]></Calculation>");
                s += &display_calc(&p);
            }
            s += "</ScriptTrigger>";
        }
        match s.is_empty() {
            true => s,
            false => format!("<ScriptTriggers>{s}</ScriptTriggers>"),
        }
    };
    for l in m.layouts() {
        let to = (l.table_occurrence & 0xFFF) as u32;
        x.open(
            "Layout",
            &[
                ("width", l.width.to_string()),
                (
                    "quickFind",
                    tf(l.options & fmp12::layouts::setup::NO_QUICK_FIND == 0),
                ),
                (
                    "includeInMenu",
                    tf(l.flags & fmp12::layouts::setup::HIDDEN == 0),
                ),
                ("id", l.id.to_string()),
                ("name", l.name.clone()),
            ],
        );
        x.empty(
            "Table",
            &[
                ("id", l.table_occurrence.to_string()),
                ("name", m.occ_name(to)),
            ],
        );
        let set = match l.menu_set {
            0 => crate::layout_setup::t("[File Default]").into(),
            id => m.set_name(u32::try_from(id).ok(), fr),
        };
        x.empty(
            "CustomMenuSet",
            &[("id", l.menu_set.to_string()), ("name", set)],
        );
        if let Some(t) = db.themes.iter().find(|t| t.number == l.theme) {
            x.empty(
                "Theme",
                &[("id", t.number.to_string()), ("name", t.name.clone())],
            );
        }
        let ids: Vec<u32> = l.objects.iter().map(|o| o.id as u32).collect();
        if let Ok(objs) = fmstore::xmlcopy::layout_objects(&m.bytes, l.id, &ids, &copts, 0) {
            x.s += &clip_form(&objs, |key| {
                let on = key
                    .parse()
                    .ok()
                    .and_then(|o| triggers.objects.get(&(l.id, o)));
                trigger_xml(on.map_or(&[], Vec::as_slice))
            });
        }
        let on = trigger_xml(triggers.layouts.get(&l.id).map_or(&[], Vec::as_slice));
        if !on.is_empty() {
            x.line(&on);
        }
        x.close("Layout");
    }
    x.close("LayoutCatalog");
    // ValueListCatalog.
    x.open("ValueListCatalog", &[]);
    if inc(VALUE_LISTS) {
        for v in &db.value_lists {
            x.open(
                "ValueList",
                &[("id", v.id.to_string()), ("name", v.name.clone())],
            );
            match &v.source {
                fmp12::valuelists::Source::Custom(s) => {
                    x.empty("Source", &[("value", "Custom".into())]);
                    x.open("CustomValues", &[]);
                    for t in s.split(['\r', '\n']).filter(|t| !t.is_empty()) {
                        x.text("Text", &[], t);
                    }
                    x.close("CustomValues");
                }
                fmp12::valuelists::Source::Field { to, field, .. } => {
                    x.open("Source", &[("value", "Field".into())]);
                    x.empty(
                        "PrimaryField",
                        &[
                            ("table", m.occ_name(*to)),
                            ("id", field.to_string()),
                            ("name", m.field_name(*to, *field)),
                        ],
                    );
                    x.close("Source");
                }
                _ => x.empty("Source", &[]),
            }
            x.close("ValueList");
        }
    }
    x.close("ValueListCatalog");
    // ScriptCatalog: each step as on the clipboard, with its StepText.
    x.open("ScriptCatalog", &[]);
    // As the Script Workspace shows it.
    let step_text = |st| m.step(st, &sn, fr);
    let stored = fmstore::scripts::read_scripts(&m.bytes).unwrap_or_default();
    for s in m.scripts() {
        x.open(
            "Script",
            &[
                ("includeInMenu", tf(s.in_menu())),
                ("SiriShortcutVisible", tf(false)),
                (
                    "runFullAccess",
                    tf(stored.get(&s.id).is_some_and(|x| x.full_access())),
                ),
                ("id", s.id.to_string()),
                ("name", s.name.clone()),
            ],
        );
        x.open("StepList", &[]);
        let all: Vec<usize> = (0..s.steps.len()).collect();
        let clip = fmstore::clipboard::copy(
            &m.bytes,
            fmstore::clipboard::Selection::Steps {
                script: s.id,
                positions: &all,
            },
            Some(&text),
        )
        .ok()
        .flatten()
        .map(|(_, c)| step_bodies(&c))
        .unwrap_or_default();
        for (i, st) in s.steps.iter().enumerate() {
            let name = if fr {
                script::text::step_name_fr(st.id)
            } else {
                fmstore::xmlcopy::step_name(st.id)
            }
            .map_or_else(|| st.id.to_string(), str::to_string);
            x.open(
                "Step",
                &[
                    ("enable", tf(st.enabled)),
                    ("id", st.id.to_string()),
                    ("name", name),
                ],
            );
            x.text("StepText", &[], &step_text(st));
            if let Some(body) = clip.get(i).filter(|b| !b.is_empty()) {
                x.line(&clip_form(body, |_| String::new()));
            }
            x.close("Step");
        }
        x.close("StepList");
        x.close("Script");
    }
    x.close("ScriptCatalog");
    // Security.
    let set_name = |id: u32| {
        db.privilege_sets
            .iter()
            .find(|p| p.id == id)
            .map_or(String::new(), |p| p.name.clone())
    };
    x.open("AccountCatalog", &[]);
    if inc(ACCOUNTS) {
        for ac in &db.accounts {
            x.open(
                "Account",
                &[
                    ("id", ac.id.to_string()),
                    ("privilegeSet", set_name(ac.privilege_set)),
                    ("changePasswordOnNextLogin", tf(ac.must_change)),
                    ("managedBy", "FileMaker".into()),
                    (
                        "status",
                        if ac.active { "Active" } else { "Inactive" }.into(),
                    ),
                    ("name", ac.name.clone()),
                ],
            );
            x.text("Description", &[], &ac.description);
            x.close("Account");
        }
    }
    x.close("AccountCatalog");
    x.open("PrivilegesCatalog", &[]);
    for p in &db.privilege_sets {
        x.empty(
            "PrivilegeSet",
            &[
                ("id", p.id.to_string()),
                ("comment", p.description.clone()),
                ("name", p.name.clone()),
            ],
        );
    }
    x.close("PrivilegesCatalog");
    x.open("ExtendedPrivilegeCatalog", &[]);
    for e in &m.extended {
        x.empty(
            "ExtendedPrivilege",
            &[
                ("id", e.id.to_string()),
                ("comment", e.description.clone()),
                ("name", e.keyword.clone()),
            ],
        );
    }
    x.close("ExtendedPrivilegeCatalog");
    if inc(FILE_ACCESS) {
        x.open("AuthFileCatalog", &[("requireAuthorization", tf(false))]);
        x.empty("Inbound", &[]);
        x.empty("Outbound", &[]);
        x.close("AuthFileCatalog");
    }
    x.open("CustomFunctionCatalog", &[]);
    if inc(FUNCTIONS) {
        for f in db
            .custom_functions
            .list
            .iter()
            .filter(|f| f.kind == fmp12::custom_functions::Kind::Function)
        {
            x.open(
                "CustomFunction",
                &[("id", f.id.to_string()), ("name", f.name.clone())],
            );
            if let Some(c) = db.custom_functions.formulas.get(&f.id) {
                x.calc(&m.calc(c, fr));
            }
            x.close("CustomFunction");
        }
    }
    x.close("CustomFunctionCatalog");
    if m.sources.is_empty() {
        x.empty("ExternalDataSourcesCatalog", &[]);
    } else {
        // Named as in Save a Copy as XML (IO-07), 🔸 the form.
        x.open("ExternalDataSourcesCatalog", &[]);
        for s in m.sources.values() {
            x.open(
                "ExternalDataSource",
                &[("id", s.id.to_string()), ("name", s.name.clone())],
            );
            let paths: Vec<String> = s.paths.iter().map(|p| p.display()).collect();
            x.text("UniversalPathList", &[], &paths.join("\n"));
            x.close("ExternalDataSource");
        }
        x.close("ExternalDataSourcesCatalog");
    }
    x.open("CustomMenuSetCatalog", &[]);
    if inc(MENU_SETS) {
        for s in m.sets.values() {
            x.empty(
                "CustomMenuSet",
                &[("id", s.id.to_string()), ("name", s.name.clone())],
            );
        }
    }
    x.close("CustomMenuSetCatalog");
    x.open("CustomMenuCatalog", &[]);
    if inc(MENUS) {
        for mn in m.menus.values() {
            x.open(
                "CustomMenu",
                &[("id", mn.id.to_string()), ("name", mn.name.clone())],
            );
            x.empty("MenuItemList", &[("count", mn.items.len().to_string())]);
            x.close("CustomMenu");
        }
    }
    x.close("CustomMenuCatalog");
    x.open("Options", &[]);
    let enc = if db.encrypted_at_rest {
        "AES_256"
    } else {
        "None"
    };
    x.empty("Encryption", &[("type", enc.into())]);
    x.open("OnOpen", &[]);
    x.text("MinimumAllowedVersion", &[], "12.0");
    let opts = m.file_options();
    x.text("HideAllToolbars", &[], &tf(opts.flags.hide_toolbars));
    if let Some(id) = opts.open_layout {
        x.empty("Layout", &[("id", id.to_string()), ("name", sn.layout(id))]);
    }
    x.close("OnOpen");
    x.text("DefaultCustomMenuSet", &[], &m.default_set(i18n::french()));
    x.text("DefaultTheme", &[], m.default_theme());
    let on = trigger_xml(&triggers.file);
    if !on.is_empty() {
        x.line(&on);
    }
    x.close("Options");
    x.open("ThemeCatalog", &[]);
    for t in &db.themes {
        x.open("Theme", &[("name", t.name.clone())]);
        x.empty("CustomStyles", &[]);
        x.empty("DefaultStyles", &[]);
        x.close("Theme");
    }
    x.close("ThemeCatalog");
    x.close("File");
    x.close("FMPReport");
    x.s
}

/// The children of each `Step` of a clipboard snippet, in order
/// (`""` for an empty step).
fn step_bodies(snippet: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = snippet;
    while let Some(i) = rest.find("<Step ") {
        rest = &rest[i..];
        let Some(gt) = rest.find('>') else { break };
        if rest[..gt].ends_with('/') {
            out.push(String::new());
            rest = &rest[gt + 1..];
            continue;
        }
        let Some(end) = rest.find("</Step>") else {
            break;
        };
        out.push(rest[gt + 1..end].to_string());
        rest = &rest[end + 7..];
    }
    out
}

/// Writes the report files into `dir`.
pub fn write(dir: &Path, files: &[(String, Vec<u8>)]) -> std::io::Result<()> {
    for (rel, bytes) in files {
        let p = dir.join(rel);
        if let Some(parent) = p.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(p, bytes)?;
    }
    Ok(())
}

// ---------------------------------------------------------------- the App

impl App {
    /// The files the report can include: this window's and the other open
    /// files, opened with full access (§2.1.1).
    /// Whole in [`App::with_open_files`] only. The browser saves this
    /// window's file.
    fn ddr_files(&self) -> impl Iterator<Item = &App> {
        let others = self.others.iter();
        std::iter::once(self)
            .chain(others.filter(|_| cfg!(not(target_arch = "wasm32"))))
            .filter(|a| a.doc.as_ref().is_some_and(|d| d.db.full_access()))
    }

    /// Those files, all checked.
    pub(crate) fn listed_files(&self) -> Vec<Listed> {
        self.ddr_files()
            .filter_map(|a| Some((a.wins.file, a.doc.as_ref()?)))
            .map(|(file, d)| Listed {
                file,
                name: format!("{}.fmp12", d.name),
                on: true,
            })
            .collect()
    }

    /// The files checked in `list` that are still open.
    pub(crate) fn checked_files(&self, list: &[Listed]) -> Vec<&App> {
        self.ddr_files()
            .filter(|a| list.iter().any(|f| f.on && f.file == a.wins.file))
            .collect()
    }

    /// Tools › Database Design Report… (§2.1.1).
    pub(crate) fn open_ddr(&mut self) {
        self.with_open_files(|a| {
            a.app15.ddr = Some(Dialog {
                files: a.listed_files(),
                include: [true; 7],
                xml: false,
                auto_open: true,
            });
        });
    }

    /// The report's files for the checked files of `dlg`.
    pub(crate) fn ddr_report(
        &self,
        stem: &str,
        dlg: &Dialog,
        date: &str,
        time: &str,
    ) -> Vec<(String, Vec<u8>)> {
        let apps = self.checked_files(&dlg.files);
        let scripts: Vec<Vec<Script>> = apps
            .iter()
            .map(|a| match (&a.engine, a.workspace.dirty) {
                (_, true) => a.workspace.scripts.clone(),
                (Some(e), false) => e.scripts.clone(),
                (None, false) => Vec::new(),
            })
            .collect();
        let models: Vec<Model<'_>> = apps
            .iter()
            .zip(&scripts)
            .filter_map(|(a, s)| {
                let d = a.doc.as_ref()?;
                let bytes =
                    crate::saved_bytes(d, Some(s)).unwrap_or_else(|_| d.file.bytes().to_vec());
                let folder = d
                    .path
                    .as_ref()
                    .and_then(|p| std::path::absolute(p).ok()?.parent().map(Path::to_path_buf))
                    .map(|p| {
                        let mut s = p.to_string_lossy().into_owned();
                        s.push(std::path::MAIN_SEPARATOR);
                        s
                    })
                    .unwrap_or_default();
                Some(Model {
                    name: d.name.clone(),
                    folder,
                    db: &d.db,
                    layouts: &d.layouts,
                    scripts: s,
                    extended: fmp12::security::Security::load(&d.file)
                        .map(|x| x.extended)
                        .unwrap_or_default(),
                    menus: fmstore::menus::read_menus(&bytes).unwrap_or_default(),
                    sets: fmstore::menus::read_menu_sets(&bytes).unwrap_or_default(),
                    sources: fmstore::occurrences::read_sources(&bytes).unwrap_or_default(),
                    bytes,
                })
            })
            .collect();
        let o = Options {
            include: dlg.include,
            fr: i18n::french(),
            date: date.into(),
            time: time.into(),
        };
        if dlg.xml {
            xml(stem, &models, &o)
        } else {
            html(stem, &models, &o)
        }
    }

    /// The local date and time in the system's formats (§2.1.2, §2.1.3).
    pub(crate) fn ddr_now(&self) -> (String, String) {
        let get = |s: &str| self.in_system_formats(s).unwrap_or_default();
        (get("Get ( CurrentDate )"), get("Get ( CurrentTime )"))
    }

    /// The value of `source` in the computer's formats, not the file's.
    fn in_system_formats(&self, source: &str) -> Option<String> {
        let (d, t) = (self.doc.as_ref()?, self.table()?);
        let v = calc::value::to_cal(&d.db.eval_source(source, t, 0, None));
        Some(v.to_text(calc::functions::system_locale()))
    }

    /// The dialog (§2.1.1); *Créer* asks where with « Enregistrer le
    /// rapport », writes the report and opens it when asked to.
    pub(crate) fn ddr_ui(&mut self, ctx: &egui::Context) {
        let Some(mut dlg) = self.app15.ddr.take() else {
            return;
        };
        let mut done = None;
        let title = l(
            "Rapport sur la structure des bases de données",
            "Database Design Report",
        );
        // VIS-91: capture pixels from `wpf::origin`.
        let shut = wpf::dialog(ctx, "app15_ddr", title, [585.0, 500.0], |ui| {
            let o = wpf::origin(ui);
            let intro = l(
                "Créez un rapport XML ou HTML (compatible Web) sur la structure de vos bases de données. Seuls les fichiers ouverts avec toutes les autorisations peuvent être inclus. Un fichier est identifié par \"*\" lorsqu'un sous-ensemble de ses tables est sélectionné.",
                "Create an XML or HTML (web compatible) report on the structure of your databases. Only files opened with full access can be included. A file is marked with \"*\" when a subset of its tables is selected.",
            );
            let shown = l(
                "Créez un rapport XML ou HTML (compatible Web) sur la structure de vos bases de données. Seuls les
fichiers ouverts avec toutes les autorisations peuvent être inclus. Un fichier est identifié par \"*\" lorsqu'un
sous-ensemble de ses tables est sélectionné.",
                "Create an XML or HTML (web compatible) report on the structure of your databases. Only files opened with full access can be included. A file is marked with \"*\" when a subset of its tables is selected.",
            );
            wpf::para_lines(ui, at(o, [11.0, 42.0, 546.0, 45.0]), intro, shown);
            for y in [238.0, 391.0, 456.0] {
                wpf::separator(ui, at(o, [11.0, y, 564.0, 1.0]));
            }
            let checked = |on: bool, s: &str| match (i18n::french(), on) {
                (true, true) => format!("Vérifié {s}"),
                (true, false) => format!("Non vérifié {s}"),
                (false, true) => format!("Checked {s}"),
                (false, false) => format!("Unchecked {s}"),
            };
            let files = l("Fichiers disponibles :", "Available Files:");
            let fields = l(
                "Incl. rubriques de tab. ds fichier sélec.:",
                "Include fields from tables in selected file:",
            );
            let include = l("Inclure au rapport :", "Include in Report:");
            for (x, y, w, h, s) in [
                (11.0, 109.0, 276.0, 117.0, files),
                (301.0, 109.0, 274.0, 117.0, fields),
                (11.0, 263.0, 564.0, 117.0, include),
            ] {
                wpf::ink(ui, o, x, y - 17.0, s, wpf::INK);
                let r = at(o, [x, y, w, h]);
                let line = if y < 200.0 && x < 100.0 {
                    0xB7D9ED
                } else {
                    0x828790
                };
                wpf::list_box(ui, r, crate::chrome::rgb(line));
                crate::chrome::region(ui, r, s);
            }
            // 🔸 whether the fields list fills when a file line is selected.
            let inner = at(o, [13.0, 111.0, 272.0, 113.0]);
            let mut rows = ui.new_child(egui::UiBuilder::new().max_rect(inner));
            rows.set_clip_rect(inner.intersect(ui.clip_rect()));
            egui::ScrollArea::vertical()
                .id_salt("ddr_files")
                .auto_shrink(false)
                .show(&mut rows, |ui| {
                    ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
                    for Listed { name, on, .. } in &mut dlg.files {
                        let size = egui::vec2(272.0, 22.0);
                        let (rr, _) = ui.allocate_exact_size(size, egui::Sense::hover());
                        wpf::named_row(ui, rr.with_max_y(rr.bottom() - 1.0), &checked(*on, name));
                        wpf::check_bare(ui, at(rr.min, [4.0, 4.0, 16.0, 15.0]), name, on, true);
                        wpf::text(ui, rr.min, 50.0, 3.0, name, wpf::ROW_INK);
                    }
                });
            let inner = at(o, [13.0, 265.0, 560.0, 113.0]);
            let mut rows = ui.new_child(egui::UiBuilder::new().max_rect(inner));
            rows.set_clip_rect(inner.intersect(ui.clip_rect()));
            egui::ScrollArea::vertical()
                .id_salt("ddr_include")
                .auto_shrink(false)
                .show(&mut rows, |ui| {
                    ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
                    for (i, (fr, en)) in INCLUDE.iter().enumerate() {
                        let size = egui::vec2(543.0, 22.0);
                        let (rr, _) = ui.allocate_exact_size(size, egui::Sense::hover());
                        let s = l(fr, en);
                        let on = &mut dlg.include[i];
                        wpf::named_row(ui, rr.with_max_y(rr.bottom() - 1.0), &checked(*on, s));
                        let ro = rr.min - egui::vec2(13.0, 265.0);
                        wpf::check_bare(ui, at(ro, [17.0, 269.0, 16.0, 15.0]), s, on, true);
                        wpf::text(ui, ro, 35.0, 268.0, s, wpf::ROW_INK);
                    }
                });
            for (y, w, s) in [
                (401.0, 103.0, l("Format du rapport :", "Report Format:")),
                (461.0, 108.0, l("Gestion des fichiers :", "File Handling:")),
            ] {
                crate::chrome::region(ui, at(o, [13.0, y, 120.0, 16.0]), s);
                wpf::text_in(ui, at(o, [13.0, y, w, 15.0]), s, s, wpf::INK);
            }
            if wpf::radio_in(
                ui,
                at(o, [158.0, 401.0, 90.0, 16.0]),
                "HTML",
                !dlg.xml,
                true,
            ) {
                dlg.xml = false;
            }
            if wpf::radio_in(ui, at(o, [158.0, 424.0, 90.0, 16.0]), "XML", dlg.xml, true) {
                dlg.xml = true;
            }
            let auto = l(
                "Ouverture automatique du rapport après sa création",
                "Automatically open report when done",
            );
            let r = at(o, [158.0, 461.0, 310.0, 16.0]);
            wpf::check_in(ui, r, auto, true, &mut dlg.auto_open, true);
            let any = dlg.files.iter().any(|f| f.on);
            let b = |x: f32, s: &str, on: bool, default: bool| {
                wpf::button(ui, at(o, [x, 489.0, 75.0, 22.0]), s, on, default).clicked()
            };
            if b(419.0, l("Créer", "Create"), any, true) {
                done = Some(true);
            }
            if b(500.0, l("Annuler", "Cancel"), true, false) {
                done = Some(false);
            }
        });
        if shut {
            done = Some(false);
        }
        match done {
            Some(true) => self.with_open_files(move |a| a.create_ddr(&dlg)),
            Some(false) => {}
            None => self.app15.ddr = Some(dlg),
        }
    }

    /// *Créer*: « Enregistrer le rapport », `Sommaire.html` or
    /// `Sommaire.xml` (§2.1.1).
    #[cfg(not(target_arch = "wasm32"))]
    fn create_ddr(&mut self, dlg: &Dialog) {
        let (ext, ty) = if dlg.xml {
            ("xml", "XML (*.xml)")
        } else {
            ("html", "HTML (*.html)")
        };
        let Some(p) = crate::launch::save_file(
            rfd::FileDialog::new()
                .set_title(l("Enregistrer le rapport", "Save Report"))
                .add_filter(ty, &[ext])
                .set_file_name(format!("{}.{ext}", l("Sommaire", "Summary"))),
        ) else {
            return;
        };
        let stem = p
            .file_stem()
            .map_or("Sommaire".into(), |s| s.to_string_lossy().into_owned());
        let dir: PathBuf = p.parent().map(Path::to_path_buf).unwrap_or_default();
        let (date, time) = self.ddr_now();
        let files = self.ddr_report(&stem, dlg, &date, &time);
        if let Err(e) = write(&dir, &files) {
            self.error = Some(e.to_string());
            return;
        }
        if dlg.auto_open {
            crate::script_ui::open_file(&dir.join(format!("{stem}.{ext}")));
        }
    }

    #[cfg(target_arch = "wasm32")]
    fn create_ddr(&mut self, _dlg: &Dialog) {}
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    fn report(xml: bool, include: [bool; 7]) -> Vec<(String, Vec<u8>)> {
        let app = crate::ui_tests::shop_app();
        let dlg = Dialog {
            files: app.listed_files(),
            include,
            xml,
            auto_open: false,
        };
        app.ddr_report("R5_HTML", &dlg, "14/12/2026", "18:21:23")
    }

    fn text(files: &[(String, Vec<u8>)], rel: &str) -> String {
        let b = &files.iter().find(|f| f.0 == rel).expect(rel).1;
        if b.starts_with(&[0xFF, 0xFE]) {
            let u: Vec<u16> = b[2..]
                .chunks(2)
                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                .collect();
            String::from_utf16(&u).unwrap()
        } else {
            String::from_utf8(b.clone()).unwrap()
        }
    }

    /// D02: the HTML report's files; D03: the overview row's links; the
    /// frameset, navigation and detail anchors (§2.1.2).
    #[test]
    fn html_report() {
        let files = report(false, [true; 7]);
        let app = crate::ui_tests::shop_app();
        let f = app.doc.as_ref().unwrap().name.clone();
        let names: Vec<&str> = files.iter().map(|x| x.0.as_str()).collect();
        assert_eq!(
            names,
            [
                "R5_HTML.html".to_string(),
                "Styles.css".into(),
                format!("{f}_ddr/index.html"),
                format!("{f}_ddr/{f}_n.html"),
                format!("{f}_ddr/{f}.html"),
                format!("{f}_ddr/Styles.css"),
            ]
        );
        let overview = text(&files, "R5_HTML.html");
        assert!(
            overview
                .starts_with("<!DOCTYPE HTML PUBLIC \"-//W3C//DTD HTML 4.01 Transitional//EN\"")
        );
        assert!(overview.contains("charset=UTF-8"));
        assert!(overview.contains("14/12/2026"));
        assert!(overview.contains(&format!("<a href=\"./{f}_ddr/index.html\">{f}.fmp12</a>")));
        for anchor in [
            "valTablesSectionAnchor_",
            "valRelationshipsSectionAnchor_",
            "valLayoutsSectionAnchor_",
            "valValueListsSectionAnchor_",
            "valScriptsSectionAnchor_",
            "valAccountsSectionAnchor_",
        ] {
            assert!(
                overview.contains(&format!("./{f}_ddr/index.html?{anchor}")),
                "{anchor}"
            );
        }
        assert!(!overview.contains("FileMaker"), "BaseCraft's name only");
        let frames = text(&files, &format!("{f}_ddr/index.html"));
        assert!(frames.contains("cols=\"150,*\"") && frames.contains(&format!("{f}_n.html")));
        let nav = text(&files, &format!("{f}_ddr/{f}_n.html"));
        assert!(nav.contains("href=\"../R5_HTML.html\" target=\"_top\""));
        for (a, ..) in NAV.iter().filter(|n| !n.0.is_empty()) {
            assert!(nav.contains(&format!("#{a}\"")), "{a}");
        }
        let d = text(&files, &format!("{f}_ddr/{f}.html"));
        assert!(d.contains("<title></title>"));
        for (a, ..) in NAV.iter().filter(|n| !n.0.is_empty()) {
            assert!(d.contains(&format!("<a name=\"{a}\">")), "{a}");
        }
        assert!(d.contains("valThemesSectionAnchor_"));
        assert!(d.contains("valFileAccessInboundSectionAnchor_"));
        let db = &app.doc.as_ref().unwrap().db;
        let t = &db.tables[0];
        assert!(d.contains(&format!("{}TableAnchor_", t.id)));
        assert!(d.contains(&format!("{}FieldAnchor_", t.fields[0].id)));
        assert!(
            d.contains(&format!(
                "Nom de table : {} - {} Rubriques",
                t.name,
                t.fields.len()
            )) || !i18n::french()
        );
        let ls = &app.doc.as_ref().unwrap().layouts;
        let l = ls
            .iter()
            .find(|l| {
                l.objects
                    .iter()
                    .any(|o| o.kind == fmp12::layouts::kind::FIELD)
            })
            .unwrap();
        assert!(d.contains(&format!("{}LayoutAnchor_toc", l.id)));
        let fo = l
            .objects
            .iter()
            .find(|o| o.kind == fmp12::layouts::kind::FIELD)
            .unwrap();
        assert!(d.contains(&object_anchor("Field", &fo.bounds)));
        let r = &db.relationships[0];
        assert!(d.contains(&format!("{}RelationshipAnchor_", rel_name_for(db, r))));
        // Unchecking Liens leaves its section and navigation entries out.
        let mut inc = [true; 7];
        inc[RELATIONSHIPS] = false;
        let files = report(false, inc);
        let d = text(&files, &format!("{f}_ddr/{f}.html"));
        assert!(!d.contains("valDetailsSectionAnchor_"));
    }

    fn rel_name_for(db: &Database, r: &fmp12::graph::Relationship) -> String {
        let n = |to: u32| {
            db.occurrences
                .iter()
                .find(|o| o.id == to)
                .unwrap()
                .name
                .clone()
        };
        format!("{}={}", n(r.left), n(r.right))
    }

    /// §2.1.2: the object anchor's form.
    #[test]
    fn object_anchor_form() {
        let b = fmp12::layouts::Bounds {
            top: 186.0,
            left: 138.0,
            bottom: 218.0,
            right: 259.0,
        };
        assert_eq!(
            object_anchor("Field", &b),
            "Field186.0000000138.0000000218.0000000259.0000000LayoutObjectAnchor_"
        );
    }

    /// D02b: the XML report: the summary and `<file>_fmp12.xml`, UTF-16
    /// LE with a BOM, `<?xml version="1.0"?>`, tabs and LF, the summary's
    /// elements in §2.1.3's order, the detail's catalogues in order.
    #[test]
    fn xml_report() {
        let files = report(true, [true; 7]);
        let app = crate::ui_tests::shop_app();
        let d = app.doc.as_ref().unwrap();
        let f = d.name.clone();
        let names: Vec<&str> = files.iter().map(|x| x.0.as_str()).collect();
        assert_eq!(names, ["R5_HTML.xml".to_string(), format!("{f}_fmp12.xml")]);
        for (_, b) in &files {
            assert_eq!(&b[..2], &[0xFF, 0xFE]);
        }
        let s = text(&files, "R5_HTML.xml");
        let v = env!("CARGO_PKG_VERSION");
        let db = &d.db;
        let head = format!(
            "<?xml version=\"1.0\"?>\n<FMPReport creationTime=\"18:21:23\" creationDate=\"14/12/2026\" type=\"Summary\" version=\"{v}\">\n\t<File link=\".//{f}_fmp12.xml\" name=\"{f}.fmp12\" path=\"\">\n\t\t<BaseTables count=\"{}\"/>\n\t\t<Tables count=\"{}\"/>\n\t\t<Relationships count=\"{}\"/>\n",
            db.tables.len(),
            db.occurrences.len(),
            db.relationships.len()
        );
        assert!(s.starts_with(&head), "{s}");
        let order = [
            "BaseTables",
            "Tables",
            "Relationships",
            "Accounts",
            "Privileges",
            "ExtendedPrivileges",
            "FileAccess",
            "Layouts",
            "Scripts",
            "ValueLists",
            "CustomFunctions",
            "FileReferences",
            "CustomMenuSets",
            "CustomMenus",
        ];
        let at: Vec<usize> = order
            .iter()
            .map(|e| s.find(&format!("<{e} ")).unwrap())
            .collect();
        assert!(at.windows(2).all(|w| w[0] < w[1]));
        assert!(s.ends_with("\t</File>\n</FMPReport>\n"));
        assert!(!s.contains('\r'));
        let r = text(&files, &format!("{f}_fmp12.xml"));
        assert!(r.starts_with(&format!(
            "<?xml version=\"1.0\"?>\n<FMPReport link=\"R5_HTML.xml\" creationTime=\"18:21:23\" creationDate=\"14/12/2026\" type=\"Report\" version=\"{v}\">"
        )));
        let cats = [
            "BaseTableCatalog",
            "BaseDirectoryCatalog",
            "RelationshipGraph",
            "LayoutCatalog",
            "ValueListCatalog",
            "ScriptCatalog",
            "AccountCatalog",
            "PrivilegesCatalog",
            "ExtendedPrivilegeCatalog",
            "AuthFileCatalog",
            "CustomFunctionCatalog",
            "ExternalDataSourcesCatalog",
            "CustomMenuSetCatalog",
            "CustomMenuCatalog",
            "<Options>",
            "ThemeCatalog",
        ];
        let at: Vec<usize> = cats
            .iter()
            .map(|c| {
                let tag = if c.starts_with('<') {
                    c.to_string()
                } else {
                    format!("<{c}")
                };
                r.find(&format!("\n\t\t{tag}"))
                    .unwrap_or_else(|| panic!("{c}"))
            })
            .collect();
        assert!(at.windows(2).all(|w| w[0] < w[1]), "{at:?}");
        let t = &db.tables[0];
        assert!(r.contains(&format!(
            "<BaseTable id=\"{}\" records=\"{}\" comment=\"\" name=\"{}\">",
            t.id,
            t.records.len(),
            t.name
        )));
        assert!(r.contains("<JoinPredicate type=\"Equal\">"));
        assert!(
            r.contains("<Object type=\"Field\""),
            "layout objects as on the clipboard"
        );
    }

    /// §2.1.3: a layout's `quickFind` and `includeInMenu`, a script's
    /// `runFullAccess`, and the file's default menu set.
    #[test]
    fn stored_options() {
        let mut app = crate::ui_tests::shop_app();
        let d = app.doc.as_mut().unwrap();
        let l = d
            .layouts
            .iter_mut()
            .find(|l| l.table_occurrence != 0)
            .unwrap();
        l.flags |= fmp12::layouts::setup::HIDDEN;
        l.options |= fmp12::layouts::setup::NO_QUICK_FIND;
        d.db.layouts = d.layouts.clone();
        let mut b = d.file.bytes().to_vec();
        let lay = fmstore::update::Layout::default();
        let who = fmstore::tables::Author {
            user: "u",
            account: "Admin",
        };
        let set = fmstore::menus::create_menu_set(&mut b, "MSX", "", &[3], who, lay).unwrap();
        fmstore::menus::write_default_set(&mut b, set, lay).unwrap();
        let def = fmstore::scripts::ScriptDef {
            name: "Full".into(),
            in_menu: true,
            full_access: true,
            steps: vec![],
        };
        fmstore::scripts::create_script(&mut b, &def, None, who, lay).unwrap();
        d.file = d.file.replaced(b).unwrap();
        let list = fmp12::scripts::scripts(&d.file).unwrap();
        app.engine = Some(script::Engine::new(list));
        let f = app.doc.as_ref().unwrap().name.clone();
        let report = |xml: bool| {
            let dlg = Dialog {
                files: app.listed_files(),
                include: [true; 7],
                xml,
                auto_open: false,
            };
            app.ddr_report("S", &dlg, "", "")
        };
        let r = text(&report(true), &format!("{f}_fmp12.xml"));
        assert!(r.contains("quickFind=\"False\" includeInMenu=\"False\""));
        assert_eq!(r.matches("runFullAccess=\"True\"").count(), 1);
        assert!(r.contains("<DefaultCustomMenuSet>MSX</DefaultCustomMenuSet>"));
        let h = text(&report(false), &format!("{f}_ddr/{f}.html"));
        assert!(h.contains("MSX"));
        // Save a Copy as XML names the default set too (IO-07 §2.5.5).
        let file = &app.doc.as_ref().unwrap().file;
        let x = script::xmlcopy::save_as_xml(file, "f", false, false, &[]).unwrap();
        let sets = x.split_once("<CustomMenuSetCatalog").unwrap().1;
        assert!(sets.contains(&format!(
            "<CustomMenuSetReference id=\"{set}\" name=\"MSX\""
        )));
    }

    #[test]
    fn calc_chunks() {
        assert_eq!(
            chunks("Length ( fnd::eE ) + Get ( UUID )"),
            [
                (true, "Length".to_string()),
                (false, " ( fnd::eE ) + ".into()),
                (true, "Get".into()),
                (false, " ( UUID )".into()),
            ]
        );
    }

    /// §2.1.3: function names only: not a word of a text, of a comment or
    /// of a quoted name, nor an operator.
    #[test]
    fn calc_chunks_leave_texts_and_operators() {
        let src = "\"Total (EUR) \\\" (x)\" & /* a (b) */ If ( a and ( b ) ; ${c (d)} ) // e (f)";
        let of = |func: bool| {
            let c = chunks(src).into_iter().filter(|c| c.0 == func);
            c.map(|c| c.1).collect::<Vec<_>>()
        };
        assert_eq!(of(true), ["If"]);
        assert_eq!(of(false).concat(), src.replacen("If", "", 1));
    }

    /// §2.1.3: the clipboard form loses its indentation, not its values.
    #[test]
    fn clip_form_keeps_values() {
        let src = "<Object key=\"7\">\n\t<A>\n\t\t<Calculation><![CDATA[Case (\n    x ;\n\n\t1 )]]></Calculation>\n\t</A>\n\t<B>\n  </B>\n</Object>\n";
        assert_eq!(
            clip_form(src, |k| format!("[{k}]")),
            "<Object key=\"7\">\n<A>\n<Calculation><![CDATA[Case (\n    x ;\n\n\t1 )]]></Calculation><DisplayCalculation><Chunk type=\"FunctionRef\">Case</Chunk><Chunk type=\"NoRef\"> (\n    x ;\n\n\t1 )</Chunk></DisplayCalculation>\n</A>\n<B>\n  </B>\n[7]</Object>\n"
        );
    }

    fn report_of(app: &App, xml: bool) -> Vec<(String, Vec<u8>)> {
        let dlg = Dialog {
            files: app.listed_files(),
            include: [true; 7],
            xml,
            auto_open: false,
        };
        app.ddr_report("L'été #1", &dlg, "", "")
    }

    /// §2.1.2: the links and the frameset of a file whose name has an
    /// apostrophe, `#`, `%`.
    #[test]
    fn links_of_a_name_with_an_apostrophe() {
        let mut app = crate::ui_tests::shop_app();
        app.doc.as_mut().unwrap().name = "L'atelier #1 50%".into();
        let files = report_of(&app, false);
        let n = "L%27atelier%20%231%2050%25";
        let overview = text(&files, "L'été #1.html");
        assert!(overview.contains(&format!(
            "href=\"./{n}_ddr/index.html\">L'atelier #1 50%.fmp12<"
        )));
        let dir = "L'atelier #1 50%_ddr";
        let frames = text(&files, &format!("{dir}/index.html"));
        assert!(frames.contains(&format!("src=\"{n}_n.html\"")));
        assert!(frames.contains(&format!("src=\"{n}.html' + (a")));
        assert!(!frames.contains("L'atelier"));
        let nav = text(&files, &format!("{dir}/L'atelier #1 50%_n.html"));
        assert!(nav.contains("href=\"../L%27%C3%A9t%C3%A9%20%231.html\""));
        assert!(nav.contains(&format!("href=\"{n}.html#valTables")));
    }

    /// §2.1.2: the row of a field in the table « Rubriques ».
    fn field_row<'a>(page: &'a str, name: &str) -> &'a str {
        let end = format!("FieldAnchor_\"></a>{name}</td>");
        let at = page.find(&end).unwrap_or_else(|| panic!("{name}"));
        page[at..].split_once("</tr>").unwrap().0
    }

    /// §2.1.2: a merge field is shown by name and counts as a use; a
    /// script is listed for the fields it names, not for one whose name
    /// starts the same or that a text quotes. LAY-09 §2.4.
    #[test]
    fn field_usage() {
        use fmp12::schema::DataType;
        use fmp12::schema_edit::FieldSpec;
        let mut app = crate::ui_tests::shop_app();
        let d = app.doc.as_mut().unwrap();
        let i =
            d.db.tables
                .iter()
                .find(|t| t.name == "Invoices")
                .unwrap()
                .id;
        let spec = FieldSpec::new("SizeMax", DataType::Text);
        let f = d.db.add_field(&mut d.file, i, &spec).unwrap();
        let l = d.layouts.iter_mut().find(|l| l.name == "Invoices").unwrap();
        let to = (l.table_occurrence & 0xFFF) as u32;
        let stored = fmp12::layouts::merge_ref_text(to, f, false);
        l.objects.push(fmp12::layouts::LayoutObject {
            id: 300,
            kind: fmp12::layouts::kind::TEXT,
            text: Some(format!("Max: <<{stored}>>")),
            ..Default::default()
        });
        d.db.layouts = d.layouts.clone();
        let v = "\"Invoices::ClientId\" & Invoices::SizeMax";
        crate::trigger_tests::script(&mut app, 90, "v", v, None);
        let files = report_of(&app, false);
        let page = text(&files, "Shop_ddr/Shop.html");
        assert!(page.contains("Max: &lt;&lt;SizeMax&gt;&gt;"));
        assert!(!page.contains(['\u{1}', '\u{2}', '\u{e}']));
        let max = field_row(&page, "SizeMax");
        assert!(max.contains("LayoutAnchor_\">Invoices<"), "{max}");
        assert!(max.contains("#90ScriptAnchor_"), "{max}");
        for other in ["Size", "ClientId"] {
            let row = field_row(&page, other);
            assert!(!row.contains("ScriptAnchor_"), "{row}");
        }
    }

    /// §2.1.2 item 3: the file of a data source's table; §2.1.3: the
    /// sources counted are listed.
    #[test]
    fn data_sources() {
        let mut app = crate::ui_tests::shop_app();
        let d = app.doc.as_mut().unwrap();
        let mut b = d.file.bytes().to_vec();
        let who = fmstore::tables::Author {
            user: "u",
            account: "Admin",
        };
        let path = [fmstore::occurrences::SourcePath::parse("file:../ds/Far")];
        let lay = fmstore::update::Layout::default();
        let s = fmstore::occurrences::add_source(&mut b, "far", &path, who, lay).unwrap();
        d.file = d.file.replaced(b).unwrap();
        d.db = Database::load(&d.file).unwrap();
        let ext = fmp12::graph::external_id(s, 129);
        d.db.add_occurrence(&mut d.file, ext, "Away").unwrap();
        let page = text(&report_of(&app, false), "Shop_ddr/Shop.html");
        let file = |occ: &str| {
            let row = page.split_once(&format!("<tr><td>{occ}</td>")).unwrap().1;
            row.split_once("</tr>").unwrap().0.to_string()
        };
        assert!(file("Away").ends_with("<td>Far.fmp12</td>"));
        assert!(file("Clients").ends_with("<td>Shop.fmp12</td>"));
        let r = text(&report_of(&app, true), "Shop_fmp12.xml");
        let c = r.split_once("<ExternalDataSourcesCatalog>").unwrap().1;
        assert!(c.trim_start().starts_with(&format!(
            "<ExternalDataSource id=\"{s}\" name=\"far\">\n\t\t\t\t<UniversalPathList>file:../ds/Far</UniversalPathList>"
        )), "{c}");
    }

    /// §2.1.2 item 1, §2.1.3: the toolbars, the opening layout and the file
    /// triggers; a layout's and an object's triggers, theme and menu set;
    /// StepText and formulas in the application's language, with their
    /// lines.
    #[test]
    fn options_triggers_and_french_formulas() {
        use fmp12::triggers::event as ev;
        use fmstore::file_options::{FileOptions, Flags, write_file_options};
        let mut app = crate::ui_tests::shop_app();
        let v = "Length ( Invoices::Size )";
        crate::trigger_tests::script(&mut app, 90, "v", v, None);
        let formula = "Case (\n    Length ( \"a (b)\" ) ;\n\n    1.5\n)";
        let d = app.doc.as_mut().unwrap();
        let names = script::text::Names {
            db: &d.db,
            scripts: &[],
        };
        let formula = names.compile(formula).unwrap();
        let l = d.layouts.iter_mut().find(|l| l.name == "Invoices").unwrap();
        l.triggers = vec![crate::trigger_tests::trigger(ev::RECORD_LOAD, 90)];
        let o = l.objects.iter_mut().find(|o| o.id == 100).unwrap();
        o.triggers = vec![crate::trigger_tests::trigger(ev::OBJECT_ENTER, 90)];
        o.set_placeholder(Some(formula.0));
        let (open, theme) = (l.id, l.theme);
        d.db.layouts = d.layouts.clone();
        let mut b = d.file.bytes().to_vec();
        let opts = FileOptions {
            flags: Flags {
                hide_toolbars: true,
                ..Flags::default()
            },
            open_layout: Some(open),
            on_window_open: Some(90),
            ..FileOptions::default()
        };
        write_file_options(&mut b, &opts, Default::default()).unwrap();
        d.file = d.file.replaced(b).unwrap();
        crate::i18n::set_french(Some(true));
        calc::functions::set_use_system_formats(true);
        let page = text(&report_of(&app, false), "Shop_ddr/Shop.html");
        let r = text(&report_of(&app, true), "Shop_fmp12.xml");
        calc::functions::set_use_system_formats(false);
        crate::i18n::set_french(None);
        assert!(page.contains("<td>Masquer toutes les barres d'outils</td><td>Oui</td>"));
        assert!(page.contains(&format!(
            "<a href=\"#{open}LayoutAnchor_\">Invoices</a></td></tr>"
        )));
        assert!(page.contains(
            "<td>SurOuvertureFenetre</td><td><a href=\"#90ScriptAnchor_\">Trigger 90</a></td>"
        ));
        assert!(page.contains("Longueur ( Invoices::Size )"));
        assert!(!page.contains("Length"));

        assert!(r.contains("<HideAllToolbars>True</HideAllToolbars>"));
        assert!(r.contains(&format!("<Layout id=\"{open}\" name=\"Invoices\"/>")));
        let script = "<Script id=\"90\" name=\"Trigger 90\"/></ScriptTrigger></ScriptTriggers>";
        assert!(r.contains(&format!(
            "<ScriptTriggers><ScriptTrigger id=\"204\" action=\"SurOuvertureFenetre\">{script}"
        )));
        let modes = "browseMode=\"True\" findMode=\"False\" previewMode=\"False\"";
        assert!(r.contains(&format!(
            "<ScriptTriggers><ScriptTrigger id=\"103\" action=\"SurChargementEnregistrement\" {modes}>{script}\n\t\t\t</Layout>"
        )), "{r}");
        assert!(r.contains(&format!(
            "<ScriptTriggers><ScriptTrigger id=\"1\" action=\"SurEntreeObjet\" {modes}>{script}</Object>"
        )));
        assert!(r.contains("<CustomMenuSet id=\"0\" name=\"[Menus par défaut du fichier]\"/>"));
        assert!(r.contains(&format!("<Theme id=\"{theme}\" name=")));
        assert!(r.contains(
            "<![CDATA[Cas (\n    Longueur ( \"a (b)\" ) ;\n\n    1,5\n)]]></Calculation><DisplayCalculation><Chunk type=\"FunctionRef\">Cas</Chunk>"
        ));
        let step = r.split_once("<StepText>").unwrap().1;
        assert!(
            step.split_once("</StepText>")
                .unwrap()
                .0
                .contains("Longueur (")
        );
        assert!(step.contains("<Chunk type=\"FunctionRef\">Longueur</Chunk>"));
    }

    /// §2.1.2, §2.1.3: the creation date in the system's format, whatever
    /// the file's (this one's is English).
    #[test]
    fn creation_date_in_the_systems_format() {
        let mut app = crate::ui_tests::shop_app();
        // The file's formats are American, the test's computer is French.
        app.doc.as_mut().unwrap().db.locale = fmp12::schema::Locale::default();
        let date = "Date ( 12 ; 31 ; 2026 )";
        assert_eq!(app.in_system_formats(date).unwrap(), "31/12/2026");
    }

    /// §2.1.1 item 2: every open file has its line and its check box.
    #[test]
    fn dialog_lists_every_file() {
        use egui_kittest::kittest::Queryable;
        let mut app = crate::ui_tests::shop_app();
        for i in 1..=7 {
            let mut other = crate::ui_tests::shop_app();
            other.doc.as_mut().unwrap().name = format!("f{i}");
            app.others.push(other);
        }
        let mut h = crate::ui_tests::harness_for(app);
        h.run_steps(2);
        h.state_mut().open_ddr();
        h.run_steps(3);
        let is_box = egui::accesskit::Role::CheckBox;
        h.get_by_role_and_label(is_box, "f7.fmp12").scroll_to_me();
        h.run_steps(20);
        h.get_by_role_and_label(is_box, "f7.fmp12").click();
        h.run_steps(2);
        let dlg = h.state().app15.ddr.as_ref().unwrap();
        let off: Vec<&str> = dlg
            .files
            .iter()
            .filter(|f| !f.on)
            .map(|f| f.name.as_str())
            .collect();
        assert_eq!(off, ["f7.fmp12"]);
    }

    /// Nothing is written outside the folder given; the files land there.
    #[test]
    fn writes_into_folder() {
        let dir = std::env::temp_dir().join(format!("bc_ddr_{}", std::process::id()));
        let files = report(false, [true; 7]);
        write(&dir, &files).unwrap();
        for (rel, b) in &files {
            assert_eq!(&std::fs::read(dir.join(rel)).unwrap(), b);
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
