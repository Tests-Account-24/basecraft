//! APP-10: the right-click menus of a field, of a record's or a find
//! request's empty area, and of Layout mode's field and text objects, part
//! labels and background.
//!
//! Each item is the menu bar's command of the same name, taken from the
//! bar's own tables (`take`) with its label, shortcut and enabled state;
//! a few labels differ in French and are renamed (`fr`). An item with no
//! command in BaseCraft yet is greyed.
//!
//! A widget offers its menu ([`offer`]): on the right-click it names its
//! target, and while the menu is open it hands its response over each
//! frame; the window then shows the menu ([`App::context_menu`]) and runs
//! the item picked through the menu bar's dispatch.

use super::*;

/// A field right-clicked in Browse or Find mode.
#[derive(Clone, Debug)]
pub(crate) struct FieldTarget {
    /// Its editor, and where its text lives.
    pub focus: toolbar::Focus,
    pub field: u32,
    pub name: String,
    pub global: bool,
    /// Its font size, in points.
    pub size: f32,
}

/// What was right-clicked.
#[derive(Clone, Debug)]
pub(crate) enum Target {
    Field(FieldTarget),
    /// Browse mode: the empty area of the record.
    Record,
    /// Find mode: the empty area of the request.
    Request,
    /// Layout mode: a field object (`true`) or a text object, selected.
    Object {
        field: bool,
    },
    /// Layout mode: a part label.
    Part,
    /// Layout mode: the background of a part, no object.
    Background,
}

fn offer_id() -> egui::Id {
    egui::Id::NULL.with("bc_context_offer")
}

fn target_id() -> egui::Id {
    egui::Id::NULL.with("bc_context_target")
}

/// Widget `resp` offers a context menu: `target` names what it is on a
/// right-click (`None`: no menu).
pub(crate) fn offer(resp: &egui::Response, target: impl FnOnce() -> Option<Target>) {
    if resp.secondary_clicked() {
        let Some(t) = target() else { return };
        resp.ctx.data_mut(|d| d.insert_temp(target_id(), t));
    } else if !resp.context_menu_opened() {
        return;
    }
    resp.ctx
        .data_mut(|d| d.insert_temp(offer_id(), resp.clone()));
}

/// Field `field` of table `t`: its name, and whether it is global.
pub(crate) fn field_info(db: &engine::Database, t: u32, field: u32) -> Option<(String, bool)> {
    let table = db.table(t)?;
    Some((table.field(field)?.name.clone(), table.is_global(field)))
}

/// [`offer`] for the editor of field `field` ([`field_info`]): the
/// field's menu, none for a global field in Find mode (APP-10 §2.3). The
/// field right-clicked becomes the one the Insert commands act on.
pub(crate) fn offer_field(
    resp: &egui::Response,
    focus: toolbar::Focus,
    field: u32,
    info: Option<&(String, bool)>,
    size: f32,
) {
    offer(resp, || {
        let (name, global) = info?.clone();
        if global && focus.find.is_some() {
            return None;
        }
        toolbar::set_focus(&resp.ctx, focus);
        Some(Target::Field(FieldTarget {
            focus,
            field,
            name,
            global,
            size,
        }))
    });
}

/// A field editor's state before a right press: egui's editors take any
/// press, which would enter the field and move its cursor.
pub(crate) type Before = Option<(Option<egui::text_edit::TextEditState>, bool)>;

pub(crate) fn before_editor(ui: &egui::Ui, id: egui::Id) -> Before {
    ui.input(|i| i.pointer.button_pressed(egui::PointerButton::Secondary))
        .then(|| {
            (
                egui::TextEdit::load_state(ui.ctx(), id),
                ui.memory(|m| m.has_focus(id)),
            )
        })
}

/// After the editor: a right press on it leaves it as it was.
pub(crate) fn after_editor(ui: &egui::Ui, resp: &egui::Response, before: Before) {
    let Some((state, focused)) = before else {
        return;
    };
    if !resp.contains_pointer() {
        return;
    }
    if let Some(s) = state {
        s.store(ui.ctx(), resp.id);
    }
    if !focused {
        ui.memory_mut(|m| m.surrender_focus(resp.id));
    }
}

/// The item of `nodes` (submenus included) whose command `is` picks, as
/// the menu bar has it; taken out of `nodes`.
fn take(nodes: &mut [Node], is: &dyn Fn(&Act) -> bool) -> Node {
    find(nodes, is).unwrap_or(Sep)
}

fn find(nodes: &mut [Node], is: &dyn Fn(&Act) -> bool) -> Option<Node> {
    for n in nodes.iter_mut() {
        match n {
            Node::Item(i) if is(&i.act) => return Some(std::mem::replace(n, Sep)),
            Node::Sub { items, .. } | Node::Dyn(items) => {
                if let Some(x) = find(items, is) {
                    return Some(x);
                }
            }
            _ => {}
        }
    }
    None
}

macro_rules! cmd {
    ($nodes:expr, $p:pat) => {
        take(&mut $nodes, &|a| matches!(a, $p))
    };
}

/// `n` greyed unless `c` too.
fn on_if(mut n: Node, c: bool) -> Node {
    if let Node::Item(i) = &mut n {
        i.on &= c;
    }
    n
}

/// `n` named `label` in French (the English keeps the menu bar's).
fn fr(mut n: Node, label: &str) -> Node {
    if i18n::french() {
        match &mut n {
            Node::Item(i) => i.label = label.into(),
            Node::Sub { label: l, .. } => *l = label.into(),
            _ => {}
        }
    }
    n
}

/// A colour submenu. ponytail: no colour command in BaseCraft's menus
/// yet, and the swatches' colours are not known (APP-10 §5): *Autre
/// couleur…* greyed alone.
fn colors(fr: &str, en: &str) -> Node {
    sub(fr, en, vec![grey("Autre couleur…", "Other Color…", "")])
}

/// Find mode's operators (APP-10 §2.3): inserted, French, English.
const OPERATORS: [Option<(&str, &str, &str)>; 21] = [
    Some(("=", "=  mot entier (ou vide)", "=  Exact match")),
    Some(("==", "==  rubrique entière", "==  Match entire field")),
    None,
    Some((
        "!",
        "!   rechercher les doublons",
        "!   Find duplicate values",
    )),
    None,
    Some(("<", "<   inférieur à", "<   Less than")),
    Some(("≤", "≤  inférieur ou égal à", "≤  Less than or equal")),
    Some((">", ">   supérieur à", ">   Greater than")),
    Some(("≥", "≥  supérieur ou égal à", "≥  Greater than or equal")),
    Some(("...", "… intervalle", "… Range")),
    Some(("//", "//  date du jour", "//  Today's date")),
    Some(("?", "?   date/heure incorrecte", "?   Invalid date or time")),
    None,
    Some(("@", "@   l'un des caractères", "@   One character")),
    Some(("#", "#   l'un des chiffres", "#   One digit")),
    Some((
        "*",
        "*   zéro, un ou plusieurs caractères",
        "*   Zero or more characters",
    )),
    Some((
        "\\",
        "\\   ignorer le caractère suivant",
        "\\   Escape next character",
    )),
    Some((
        "\"\"",
        "\"\"  expression (à partir du début du mot)",
        "\"\"  Match phrase (from word start)",
    )),
    Some((
        "*\"\"",
        "*\"\"  expression (depuis n'importe quel emplacement)",
        "*\"\"  Match phrase (from anywhere)",
    )),
    None,
    Some((
        "~",
        "~   recherche souple (japonais uniquement)",
        "~   Relaxed search (Japanese only)",
    )),
];

impl App {
    /// After the window's widgets: the context menu offered, if any, and
    /// the item picked run.
    pub(crate) fn context_menu(&mut self, ctx: &egui::Context) {
        let resp = ctx.data_mut(|d| {
            let r = d.get_temp::<egui::Response>(offer_id());
            d.remove::<egui::Response>(offer_id());
            r
        });
        let Some(resp) = resp else {
            return;
        };
        let Some(t) = ctx.data(|d| d.get_temp::<Target>(target_id())) else {
            return;
        };
        let mut act = None;
        resp.context_menu(|ui| {
            let nodes = self.context_items(ctx, &t);
            draw(ui, &nodes, &mut act);
        });
        if let Some(a) = act {
            self.run_menu(ctx, a);
        }
    }

    /// The menu of `t` (APP-10 §2).
    pub(crate) fn context_items(&mut self, ctx: &egui::Context, t: &Target) -> Vec<Node> {
        match t {
            Target::Field(f) if self.mode() == Mode::Find => self.find_field_items(ctx, f),
            Target::Field(f) => self.field_items(ctx, f),
            Target::Record => self.record_items(),
            Target::Request => {
                let mut r = self.requests_menu();
                vec![
                    grey("Copier requête", "Copy Request", ""),
                    Sep,
                    cmd!(r, Act::NewRequest),
                    cmd!(r, Act::DuplicateRequest),
                    cmd!(r, Act::DeleteRequest),
                ]
            }
            Target::Object { field } => self.object_items(ctx, *field),
            Target::Part => {
                let mut ins = self.insert_menu(ctx);
                vec![
                    cmd!(ins, Act::Part),
                    Sep,
                    Sep,
                    Sep,
                    colors("Couleur de fond", "Fill Color"),
                ]
            }
            Target::Background => {
                let (mut e, mut lay) = (self.edit_menu(ctx), self.layouts_menu());
                vec![
                    cmd!(e, Act::Paste),
                    Sep,
                    sub(
                        "Style d'arrière-plan",
                        "Background Style",
                        vec![
                            checked(grey("Par défaut", "Default", ""), true),
                            grey("Noir", "Black", ""),
                            grey("Foncé", "Dark", ""),
                            grey("Gris", "Gray", ""),
                            grey("Blanc", "White", ""),
                        ],
                    ),
                    Sep,
                    cmd!(lay, Act::ChangeTheme),
                    cmd!(lay, Act::LayoutSetup),
                    cmd!(lay, Act::PartSetup),
                ]
            }
        }
    }

    /// Cut, Copy, Paste as the Edit menu has them, on field `f` only when
    /// it is the one being edited.
    fn clipboard_items(&mut self, ctx: &egui::Context, f: &FieldTarget) -> [Node; 3] {
        let entered = self.menu_state.field.is_some_and(|x| x.id == f.focus.id);
        let mut e = self.edit_menu(ctx);
        [cmd!(e, Act::Cut), cmd!(e, Act::Copy), cmd!(e, Act::Paste)].map(|n| on_if(n, entered))
    }

    /// §2.1: a field in Browse mode.
    fn field_items(&mut self, ctx: &egui::Context, f: &FieldTarget) -> Vec<Node> {
        let mut v = Vec::new();
        let entered = self.menu_state.field.is_some_and(|x| x.id == f.focus.id);
        if let Some((_, word, suggestions)) = self.selection_word().filter(|_| entered) {
            let mut s: Vec<Node> = suggestions
                .into_iter()
                .map(|w| item(w.clone(), "", true, Act::SpellPick(w)))
                .collect();
            let mut e = self.edit_menu(ctx);
            s.extend([
                Sep,
                it(
                    "Ignorer tout",
                    "Skip",
                    "",
                    true,
                    Act::SpellIgnore(word.clone()),
                ),
                it("Enregistrer", "Learn", "", true, Act::SpellLearn(word)),
                fr(cmd!(e, Act::Spell(Scope::Selection)), "Orthographe…"),
            ]);
            v.push(sub("Orthographes suggérées", "Spelling Suggestions", s));
        }
        v.extend(self.clipboard_items(ctx, f));
        let mut size = size_items();
        size.push(item(format!("{} pt", f.size), "", false, Act::None));
        let mut ins = self.insert_menu(ctx);
        let mut insert = vec![
            cmd!(ins, Act::InsertNow(_)),
            cmd!(ins, Act::InsertNow(_)),
            cmd!(ins, Act::InsertNow(_)),
        ];
        if !f.global {
            insert.extend([Sep, cmd!(ins, Act::FromIndex)]);
        }
        // ponytail: no sort by a value list in BaseCraft yet: greyed.
        let mut lists: Vec<Node> = self
            .doc
            .iter()
            .flat_map(|d| &d.db.value_lists)
            .map(|vl| item(vl.name.clone(), "", false, Act::None))
            .collect();
        if lists.is_empty() {
            lists.push(grey(
                "<Aucune liste de valeurs définie>",
                "<No Value Lists Defined>",
                "",
            ));
        }
        let browse = self.mode() == Mode::Browse;
        let sort = |fr, en, desc| it(fr, en, "", browse, Act::SortBy(f.field, desc));
        v.extend([
            Sep,
            Sep,
            sub("Corps", "Size", size),
            sub("Style", "Style", style_items()),
            colors("Couleur", "Color"),
            Sep,
            sub("Insertion", "Insert", insert),
            Sep,
            sort("Trier par ordre croissant", "Sort Ascending", false),
            sort("Trier par ordre décroissant", "Sort Descending", true),
            sub("Trier par liste de valeurs", "Sort by Value List", lists),
            Sep,
            sub("Graphique", "Chart", self.chart_items(&f.name)),
            Sep,
        ]);
        // ponytail: no find from a field's value in Browse mode yet: greyed.
        if !f.global {
            v.extend([
                grey(
                    "Rechercher les enregistrements correspondants",
                    "Find Matching Records",
                    "",
                ),
                grey("Restreindre ensemble trouvé", "Constrain Found Set", ""),
                grey("Développer Ensemble trouvé", "Extend Found Set", ""),
                Sep,
            ]);
        }
        let mut e = self.edit_menu(ctx);
        v.push(fr(
            cmd!(e, Act::ExportField),
            "Exporter le contenu de rubrique…",
        ));
        v
    }

    /// *Graphique* ›: the field alone, then by the layout's last field
    /// (APP-10 §2.1). ponytail: no quick chart in BaseCraft yet: greyed.
    fn chart_items(&self, name: &str) -> Vec<Node> {
        let last = self.doc.as_ref().and_then(|d| {
            let o = d
                .layouts
                .get(self.layout)?
                .objects
                .iter()
                .rev()
                .find(|o| o.kind == 1)?;
            let (to, f, _) = o.field?;
            let t = d.db.table_of((to & 0xFFF) as u32)?;
            Some(t.field(f as u32)?.name.clone())
        });
        let mut v = vec![item(
            l(&format!("Graphique : {name}…"), &format!("Chart: {name}…")),
            "",
            false,
            Act::None,
        )];
        if let Some(by) = last {
            v.push(item(
                l(
                    &format!("Graphique : {name} par {by}…"),
                    &format!("Chart: {name} by {by}…"),
                ),
                "",
                false,
                Act::None,
            ));
        }
        v
    }

    /// §2.3: a field in Find mode.
    fn find_field_items(&mut self, ctx: &egui::Context, f: &FieldTarget) -> Vec<Node> {
        let ops = OPERATORS
            .iter()
            .map(|o| match o {
                Some((op, fr, en)) => it(fr, en, "", true, Act::Operator(op)),
                None => Sep,
            })
            .collect();
        let mut v = Vec::from(self.clipboard_items(ctx, f));
        v.extend([Sep, sub("Opérateurs", "Operators", ops)]);
        v
    }

    /// §2.2: the empty area of a record.
    fn record_items(&mut self) -> Vec<Node> {
        let (mut r, mut file) = (self.records_menu(), self.file_menu());
        vec![
            grey("Copier enregistrement", "Copy Record", ""),
            Sep,
            cmd!(r, Act::NewRecord),
            cmd!(r, Act::DuplicateRecord),
            cmd!(r, Act::Delete { all: false }),
            Sep,
            cmd!(r, Act::Sort),
            Sep,
            sub(
                "Enregistrer/Envoyer en",
                "Save/Send Records As",
                vec![
                    cmd!(file, Act::SaveAs { excel: true }),
                    cmd!(file, Act::SaveAs { excel: false }),
                    grey("Lien snapshot…", "Snapshot Link…", ""),
                ],
            ),
            Sep,
            grey("Envoyer courrier…", "Send Mail…", ""),
        ]
    }

    /// §2.4: a field object (`field`) or a text object, in Layout mode.
    fn object_items(&mut self, ctx: &egui::Context, field: bool) -> Vec<Node> {
        let (mut e, mut fmt) = (self.edit_menu(ctx), self.format_menu());
        let mut v = vec![
            cmd!(e, Act::Cut),
            cmd!(e, Act::Copy),
            cmd!(e, Act::Paste),
            Sep,
            sub(
                "Orientation du texte (Z)",
                "Orientation",
                orientation_items(),
            ),
            Sep,
            Sep,
            Sep,
        ];
        if field {
            v.push(it("Rubrique…", "Field…", "", true, Act::SpecifyField));
        }
        v.extend([
            Sep,
            cmd!(fmt, Act::ButtonSetup),
            Sep,
            fr(cmd!(fmt, Act::Conditional), "Mise en forme conditionnelle…"),
        ]);
        if field {
            v.push(grey(
                "Définir les déclencheurs de script…",
                "Set Script Triggers…",
                "",
            ));
        }
        v.extend([
            Sep,
            colors("Couleur de fond", "Fill Color"),
            colors("Couleur de trait", "Line Color"),
            Sep,
            Sep,
            sub("Organiser", "Arrange", self.arrange_menu()),
        ]);
        v
    }
}

/// APP-10's test vectors C01–C11 on a file like the analyst's `CP`, the
/// menus opened by a right-click through egui's input; and one item of
/// each family run from the menu.
#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable;
    use fmp12::layouts::{Bounds, LayoutObject, Part};

    use super::*;
    use crate::ui_tests::harness_for;

    /// Table CP: sE (text), gT (global text), gN (global number); layout
    /// CP: a header and a body, the three fields and a text object « gT »;
    /// two records, sE « b » and « a ». Returns the table and sE.
    fn cp() -> (App, u32, u32) {
        use fmp12::schema::DataType;
        use fmp12::schema_edit::FieldSpec;
        i18n::set_french(Some(true));
        let mut file =
            fmp12::File::from_bytes(fmp12::schema_edit::new_file("CP").unwrap()).unwrap();
        let mut db = engine::Database::load(&file).unwrap();
        let t = db.tables[0].id;
        let se = db
            .add_field(&mut file, t, &FieldSpec::new("sE", DataType::Text))
            .unwrap();
        let mut ids = vec![se];
        for (n, dt) in [("gT", DataType::Text), ("gN", DataType::Number)] {
            let mut g = FieldSpec::new(n, dt);
            g.storage.global = true;
            ids.push(db.add_field(&mut file, t, &g).unwrap());
        }
        for v in ["b", "a"] {
            let r = db.new_record(t).unwrap();
            db.set_values(t, r, &[(se, v.into())]);
        }
        let to = db.occurrences.iter().find(|o| o.name == "CP").unwrap().id;
        let file = fmp12::File::from_bytes(db.save(&file).unwrap()).unwrap();
        let mut layouts = fmp12::layouts::layouts(&file).unwrap();
        let lay = layouts.iter_mut().find(|l| l.name == "CP").unwrap();
        lay.parts = vec![
            Part {
                kind: 1,
                top: 0.0,
                height: 60.0,
                ..Default::default()
            },
            Part {
                kind: 4,
                top: 60.0,
                height: 300.0,
                ..Default::default()
            },
        ];
        let rect = |top: f64, left: f64| Bounds {
            top,
            left,
            bottom: top + 22.0,
            right: left + 150.0,
        };
        lay.objects.clear();
        for (n, f) in ids.into_iter().enumerate() {
            lay.objects.push(LayoutObject {
                id: 100 + n as u64,
                kind: 1,
                bounds: rect(80.0 + 40.0 * n as f64, 120.0),
                field: Some((0x104000 | to as u64, f as u64, 1)),
                ..Default::default()
            });
        }
        lay.objects.push(LayoutObject {
            id: 200,
            kind: 2,
            bounds: Bounds {
                right: 110.0,
                ..rect(120.0, 10.0)
            },
            text: Some("gT".into()),
            ..Default::default()
        });
        let bytes = fmp12::save::save_layouts(&file, &layouts).unwrap();
        let mut app = App::default();
        app.open("CP".into(), bytes);
        let d = app.doc.as_ref().unwrap();
        app.layout = d.layouts.iter().position(|l| l.name == "CP").unwrap();
        (app, t, se)
    }

    fn harness() -> (Harness<'static, App>, u32, u32) {
        let (app, t, se) = cp();
        let mut h = harness_for(app);
        // (after the preferences' language)
        i18n::set_french(Some(true));
        h.run_steps(3);
        (h, t, se)
    }

    /// One line per entry: « — » a separator, « › » a submenu,
    /// « (gris) » greyed.
    fn rows(nodes: &[Node]) -> Vec<String> {
        let mut v = Vec::new();
        for n in nodes {
            match n {
                Sep => v.push("—".to_string()),
                Node::Dyn(x) => v.extend(rows(x)),
                Node::Item(i) => v.push(match i.on {
                    true => i.label.clone(),
                    false => format!("{} (gris)", i.label),
                }),
                Node::Sub { label, on, .. } => v.push(match on {
                    true => format!("{label} ›"),
                    false => format!("{label} › (gris)"),
                }),
            }
        }
        v
    }

    fn sub_rows(nodes: &[Node], name: &str) -> Vec<String> {
        nodes
            .iter()
            .find_map(|n| match n {
                Node::Sub { label, items, .. } if label == name => Some(rows(items)),
                _ => None,
            })
            .unwrap_or_else(|| panic!("no submenu {name}"))
    }

    fn right_click(h: &mut Harness<'_, App>, at: egui::Pos2) {
        h.hover_at(at);
        for pressed in [true, false] {
            h.event(egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Secondary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            });
        }
        h.run_steps(2);
    }

    fn at(h: &Harness<'_, App>, label: &str) -> egui::Pos2 {
        h.get_by_label(label).rect().center()
    }

    /// The menu open, as its model.
    fn menu(h: &mut Harness<'_, App>) -> Vec<Node> {
        assert!(egui::Popup::is_any_open(&h.ctx), "no menu open");
        let t = h.ctx.data(|d| d.get_temp::<Target>(target_id())).unwrap();
        let ctx = h.ctx.clone();
        h.state_mut().context_items(&ctx, &t)
    }

    fn strs(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    /// C01 (§2.1): a field not entered.
    const C01: [&str; 22] = [
        "Couper (gris)",
        "Copier (gris)",
        "Coller (gris)",
        "—",
        "—",
        "Corps ›",
        "Style ›",
        "Couleur ›",
        "—",
        "Insertion ›",
        "—",
        "Trier par ordre croissant",
        "Trier par ordre décroissant",
        "Trier par liste de valeurs ›",
        "—",
        "Graphique ›",
        "—",
        "Rechercher les enregistrements correspondants (gris)",
        "Restreindre ensemble trouvé (gris)",
        "Développer Ensemble trouvé (gris)",
        "—",
        "Exporter le contenu de rubrique… (gris)",
    ];

    /// C01, and Trier par ordre croissant sorts the found set by sE.
    #[test]
    fn c01_browse_field() {
        let (mut h, t, se) = harness();
        let p = at(&h, "CP::sE");
        right_click(&mut h, p);
        let m = menu(&mut h);
        assert_eq!(rows(&m), strs(&C01));
        assert_eq!(
            sub_rows(&m, "Insertion"),
            strs(&[
                "Date du jour",
                "Heure actuelle",
                "Nom de l'utilisateur actuel",
                "—",
                "Index…"
            ])
        );
        let size = sub_rows(&m, "Corps");
        assert_eq!(size[0], "6 (gris)");
        assert!(size.last().unwrap().ends_with(" pt (gris)"), "{size:?}");
        assert_eq!(
            sub_rows(&m, "Trier par liste de valeurs"),
            strs(&["<Aucune liste de valeurs définie> (gris)"])
        );
        assert_eq!(
            sub_rows(&m, "Graphique"),
            strs(&["Graphique : sE… (gris)", "Graphique : sE par gN… (gris)"])
        );
        // Not entered by the right-click.
        assert!(h.ctx.memory(|m| m.focused()).is_none());
        h.get_by_label("Trier par ordre croissant").click();
        h.run_steps(2);
        let app = h.state();
        let d = app.doc.as_ref().unwrap();
        let vals: Vec<String> = app.found[&t]
            .iter()
            .map(|&r| d.db.value_rep(t, r, se, 1).to_text())
            .collect();
        assert_eq!(vals, ["a", "b"]);
        assert!(!egui::Popup::is_any_open(&h.ctx));
    }

    /// C02: sE entered, « abc » selected: the suggestions first; Couper
    /// and Copier enabled. A suggestion replaces the word.
    #[test]
    fn c02_entered_with_selection() {
        let (mut h, t, se) = harness();
        crate::spelling_ui::set_main(Some(fmstore::spelling::WordList::parse("bac\nab\nAbu\n")));
        let field = at(&h, "CP::sE");
        h.get_by_label("CP::sE").click();
        h.run_steps(2);
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        h.event(egui::Event::Text("abc".into()));
        h.run_steps(2);
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        h.run_steps(2);
        right_click(&mut h, field);
        let m = menu(&mut h);
        let r = rows(&m);
        assert_eq!(r[0], "Orthographes suggérées ›");
        assert_eq!(&r[1..4], strs(&["Couper", "Copier", "Coller"]).as_slice());
        assert_eq!(r[4..], C01[3..]);
        let s = sub_rows(&m, "Orthographes suggérées");
        assert!(s.contains(&"bac".to_string()), "{s:?}");
        assert_eq!(
            s[s.len() - 4..],
            strs(&["—", "Ignorer tout", "Enregistrer", "Orthographe…"])
        );
        let ctx = h.ctx.clone();
        h.state_mut().run_menu(&ctx, Act::SpellPick("bac".into()));
        h.run_steps(2);
        let d = h.state().doc.as_ref().unwrap();
        assert_eq!(d.db.value_rep(t, 0, se, 1).to_text(), "bac");
        crate::spelling_ui::set_main(None);
    }

    /// C03: a global field: no Index…, no find items.
    #[test]
    fn c03_global_field() {
        let (mut h, ..) = harness();
        for f in ["CP::gT", "CP::gN"] {
            let p = at(&h, f);
            right_click(&mut h, p);
            let m = menu(&mut h);
            let mut want = strs(&C01);
            want.drain(17..21);
            assert_eq!(rows(&m), want, "{f}");
            assert_eq!(sub_rows(&m, "Insertion").len(), 3);
            h.key_press(egui::Key::Escape);
            h.run_steps(2);
        }
    }

    /// The record's empty area, below the fields.
    fn empty(h: &Harness<'_, App>) -> egui::Pos2 {
        h.get_by_label("CP::gN").rect().center() + egui::vec2(0.0, 120.0)
    }

    /// C04, and Nouvel enregistrement adds a record.
    #[test]
    fn c04_record_area() {
        let (mut h, t, _) = harness();
        let p = empty(&h);
        right_click(&mut h, p);
        let m = menu(&mut h);
        assert_eq!(
            rows(&m),
            strs(&[
                "Copier enregistrement (gris)",
                "—",
                "Nouvel enregistrement",
                "Dupliquer l'enregistrement",
                "Supprimer l'enregistrement…",
                "—",
                "Trier les enregistrements…",
                "—",
                "Enregistrer/Envoyer en ›",
                "—",
                "Envoyer courrier… (gris)",
            ])
        );
        assert_eq!(
            sub_rows(&m, "Enregistrer/Envoyer en"),
            strs(&["Excel…", "PDF…", "Lien snapshot… (gris)"])
        );
        h.get_by_label("Nouvel enregistrement").click();
        h.run_steps(2);
        let d = h.state().doc.as_ref().unwrap();
        assert_eq!(d.db.table(t).unwrap().records.len(), 3);
    }

    fn find_mode(h: &mut Harness<'_, App>) {
        h.state_mut().enter_find();
        h.run_steps(3);
    }

    /// C05, and Opérateurs › == inserts « == » into the field.
    #[test]
    fn c05_find_field() {
        let (mut h, _, se) = harness();
        find_mode(&mut h);
        let p = at(&h, "CP::sE");
        right_click(&mut h, p);
        let m = menu(&mut h);
        assert_eq!(
            rows(&m),
            strs(&[
                "Couper (gris)",
                "Copier (gris)",
                "Coller (gris)",
                "—",
                "Opérateurs ›"
            ])
        );
        let ops = sub_rows(&m, "Opérateurs");
        assert_eq!(ops.len(), 21);
        assert_eq!(ops[1], "==  rubrique entière");
        assert_eq!(ops[20], "~   recherche souple (japonais uniquement)");
        h.get_by_label("Opérateurs").click();
        h.run_steps(2);
        h.get_by_label("==  rubrique entière").click();
        h.run_steps(2);
        assert_eq!(h.state().request.get(&se).map(String::as_str), Some("=="));
    }

    /// C06: no menu on a global field in Find mode.
    #[test]
    fn c06_find_global_field() {
        let (mut h, ..) = harness();
        find_mode(&mut h);
        let p = at(&h, "CP::gT");
        right_click(&mut h, p);
        assert!(!egui::Popup::is_any_open(&h.ctx));
    }

    /// C07, and Nouvelle requête adds a request.
    #[test]
    fn c07_request_area() {
        let (mut h, ..) = harness();
        find_mode(&mut h);
        let p = empty(&h);
        right_click(&mut h, p);
        let m = menu(&mut h);
        assert_eq!(
            rows(&m),
            strs(&[
                "Copier requête (gris)",
                "—",
                "Nouvelle requête",
                "Dupliquer la requête",
                "Supprimer la requête (gris)",
            ])
        );
        h.get_by_label("Nouvelle requête").click();
        h.run_steps(2);
        assert_eq!(h.state().req, 1);
    }

    fn layout_mode(h: &mut Harness<'_, App>) {
        h.state_mut().enter_layout();
        h.run_steps(3);
    }

    const C08: [&str; 20] = [
        "Couper",
        "Copier",
        "Coller",
        "—",
        "Orientation du texte (Z) ›",
        "—",
        "—",
        "—",
        "Rubrique…",
        "—",
        "Configuration du bouton (gris)",
        "—",
        "Mise en forme conditionnelle…",
        "Définir les déclencheurs de script… (gris)",
        "—",
        "Couleur de fond ›",
        "Couleur de trait ›",
        "—",
        "—",
        "Organiser ›",
    ];

    /// C08: the field object, selected by the right-click; Couper cuts it.
    #[test]
    fn c08_layout_field_object() {
        let (mut h, ..) = harness();
        layout_mode(&mut h);
        let p = at(&h, "CP::gT");
        right_click(&mut h, p);
        let m = menu(&mut h);
        assert_eq!(rows(&m), strs(&C08));
        assert_eq!(
            sub_rows(&m, "Orientation du texte (Z)"),
            strs(&[
                "Horizontalement (gris)",
                "Transversalement (texte asiatique uniquement) (gris)"
            ])
        );
        let org = sub_rows(&m, "Organiser");
        assert_eq!(org[0], "Associer (gris)");
        assert_eq!(org.last().unwrap(), "Redimensionner sur ›");
        let ds = h.state().designer.as_ref().unwrap();
        assert_eq!(ds.selection(), [101]);
        h.get_by_label_contains("Couper").click();
        h.run_steps(2);
        let ds = h.state().designer.as_ref().unwrap();
        assert!(!ds.layout.objects.iter().any(|o| o.id == 101));
    }

    /// C09: a text object: C08 without Rubrique… and the triggers;
    /// Configuration du bouton enabled (LAY-02 v1.14 §2.5: a text object
    /// can be made a grouped button).
    #[test]
    fn c09_layout_text_object() {
        let (mut h, ..) = harness();
        layout_mode(&mut h);
        // The label, left of the field gT (its own name is in the Fields tab too).
        let p = at(&h, "CP::gT") - egui::vec2(120.0, 0.0);
        right_click(&mut h, p);
        let mut want = strs(&C08);
        want.remove(13);
        want[10] = "Configuration du bouton".into();
        want.remove(8);
        assert_eq!(rows(&menu(&mut h)), want);
        assert_eq!(h.state().designer.as_ref().unwrap().selection(), [200]);
    }

    /// C10: the header's part label.
    #[test]
    fn c10_part_label() {
        let (mut h, ..) = harness();
        layout_mode(&mut h);
        let p = at(&h, crate::design::part_name(1));
        right_click(&mut h, p);
        assert_eq!(
            rows(&menu(&mut h)),
            strs(&["Elément…", "—", "—", "—", "Couleur de fond ›"])
        );
    }

    /// C11, and Eléments… opens the parts dialog.
    #[test]
    fn c11_layout_background() {
        let (mut h, ..) = harness();
        layout_mode(&mut h);
        let p = empty(&h);
        right_click(&mut h, p);
        let m = menu(&mut h);
        assert_eq!(
            rows(&m),
            strs(&[
                "Coller",
                "—",
                "Style d'arrière-plan ›",
                "—",
                "Modifier le thème…",
                "Format de modèle…",
                "Eléments…",
            ])
        );
        assert_eq!(
            sub_rows(&m, "Style d'arrière-plan"),
            strs(&[
                "Par défaut (gris)",
                "Noir (gris)",
                "Foncé (gris)",
                "Gris (gris)",
                "Blanc (gris)"
            ])
        );
        h.get_by_label("Eléments…").click();
        h.run_steps(2);
        assert!(h.state().designer.as_ref().unwrap().parts_ui.is_some());
    }

    /// English: the menu bar's English labels.
    #[test]
    fn english_labels() {
        let (mut h, ..) = harness();
        i18n::set_french(Some(false));
        let p = empty(&h);
        right_click(&mut h, p);
        let r = rows(&menu(&mut h));
        i18n::set_french(None);
        assert_eq!(r[2], "New Record");
        assert_eq!(r[8], "Save/Send Records As ›");
    }
}
