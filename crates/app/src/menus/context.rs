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
    /// Its table occurrence.
    pub to: u32,
    pub name: String,
    pub global: bool,
    /// An unstored calculation: no *Insertion* › (v1.1 §2.7 item 7), and
    /// nothing pasted into it.
    pub unstored_calc: bool,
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
    /// Layout mode: the label of part `n`.
    Part(usize),
    /// Layout mode: the background of a part, no object.
    Background,
}

/// A Mac's Control-click is its right-click (one-button mice, trackpads);
/// winit gives it as the left button's. `true` from the press to the
/// release, whichever of the two is let go first.
#[derive(Default)]
pub(crate) struct ControlClick(bool);

impl egui::Plugin for ControlClick {
    fn debug_name(&self) -> &'static str {
        "control_click"
    }

    fn input_hook(&mut self, ctx: &egui::Context, input: &mut egui::RawInput) {
        if !ctx.os().is_mac() {
            return;
        }
        for e in &mut input.events {
            if let egui::Event::PointerButton {
                button: button @ egui::PointerButton::Primary,
                pressed,
                modifiers,
                ..
            } = e
            {
                if *pressed {
                    self.0 = modifiers.ctrl;
                }
                if self.0 {
                    *button = egui::PointerButton::Secondary;
                }
            }
        }
    }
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

/// A field for its menu: its name, whether it is global, whether it is
/// an unstored calculation, its table occurrence.
pub(crate) type Info = (String, bool, bool, u32);

/// The [`Info`] of field `field` of occurrence `to`.
pub(crate) fn field_info(db: &engine::Database, to: u32, field: u32) -> Option<Info> {
    let table = db.table_of(to)?;
    let f = table.field(field)?;
    let unstored = f.kind == fmp12::schema::FieldKind::Calculated && !f.def.stored();
    Some((f.name.clone(), table.is_global(field), unstored, to))
}

/// [`field_info`] of the field that object `o` shows.
pub(crate) fn object_field(
    db: &engine::Database,
    o: &fmp12::layouts::LayoutObject,
    field: u32,
) -> Option<Info> {
    field_info(db, (o.field?.0 & 0xFFF) as u32, field)
}

/// [`offer`] for the editor of field `field` ([`field_info`]): the field's menu, none for a global field in Find mode (APP-10 §2.3). The
/// field right-clicked becomes the one the Insert commands act on.
pub(crate) fn offer_field(
    resp: &egui::Response,
    focus: toolbar::Focus,
    field: u32,
    info: Option<&Info>,
    size: f32,
) {
    offer(resp, || {
        let (name, global, unstored_calc, to) = info?.clone();
        if global && focus.find.is_some() {
            return None;
        }
        toolbar::set_focus(&resp.ctx, focus);
        Some(Target::Field(FieldTarget {
            focus,
            field,
            to,
            name,
            global,
            unstored_calc,
            size,
        }))
    });
}

/// A calculation is only painted, over the record's empty area: a
/// right-click on it at `r` gives that menu the field for its target.
/// 🔸 A stored calculation (not tried in FileMaker) as an unstored one.
pub(crate) fn over_calculation(
    ui: &egui::Ui,
    r: egui::Rect,
    focus: toolbar::Focus,
    field: u32,
    info: Option<Info>,
    size: f32,
) {
    let clicked = ui.input(|i| i.pointer.button_clicked(egui::PointerButton::Secondary));
    if clicked
        && ui.rect_contains_pointer(r)
        && let Some(info) = info
    {
        let t = calculation(focus, field, info, size);
        ui.ctx().data_mut(|d| d.insert_temp(target_id(), t));
    }
}

/// [`offer`] for a calculation with a widget of its own (Table view).
pub(crate) fn offer_calculation(
    resp: &egui::Response,
    focus: toolbar::Focus,
    field: u32,
    info: Option<&Info>,
    size: f32,
) {
    offer(resp, || {
        Some(calculation(focus, field, info?.clone(), size))
    });
}

fn calculation(
    focus: toolbar::Focus,
    field: u32,
    (name, global, _, to): Info,
    size: f32,
) -> Target {
    Target::Field(FieldTarget {
        focus,
        field,
        to,
        name,
        global,
        unstored_calc: true,
        size,
    })
}

/// A field editor's state before a right press: egui's editors take any
/// press, which would enter the field and move its cursor. The third
/// value: another field was being edited.
pub(crate) type Before = Option<(Option<egui::text_edit::TextEditState>, bool, bool)>;

pub(crate) fn before_editor(ui: &egui::Ui, id: egui::Id) -> Before {
    ui.input(|i| i.pointer.button_pressed(egui::PointerButton::Secondary))
        .then(|| {
            let focused = ui.memory(|m| m.focused());
            let other =
                toolbar::last_focus(ui.ctx()).is_some_and(|f| f.id != id && Some(f.id) == focused);
            (
                egui::TextEdit::load_state(ui.ctx(), id),
                focused == Some(id),
                other,
            )
        })
}

/// After the editor: a right press on it leaves it as it was; while
/// another field is being edited, it leaves that one and enters this
/// one, the cursor where pressed (APP-10 v1.1 §2.7 item 9).
pub(crate) fn after_editor(ui: &egui::Ui, resp: &egui::Response, before: Before) {
    let Some((state, focused, other)) = before else {
        return;
    };
    if !resp.contains_pointer() {
        return;
    }
    if other && !focused {
        ui.memory_mut(|m| m.request_focus(resp.id));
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

/// Find Matching Records' step code.
const FIND_MATCHING: u16 = 155;

/// The items of submenu `label` of `nodes`; none without it.
fn items_of(nodes: Vec<Node>, label: &str) -> Vec<Node> {
    nodes
        .into_iter()
        .find_map(|n| match n {
            Node::Sub {
                label: x, items, ..
            } if x == label => Some(items),
            _ => None,
        })
        .unwrap_or_default()
}

/// Whether *Coller* is enabled: the clipboard holds something; where it
/// cannot be read, `unknown`.
fn can_paste(unknown: bool) -> bool {
    crate::fmclip::has_content().unwrap_or(unknown)
}

/// No shortcut shown, but on *Agrandir la taille* and *Réduire la taille*
/// (APP-10 v1.1 §2.7 item 4).
fn strip_keys(nodes: &mut [Node]) {
    for n in nodes {
        match n {
            Node::Item(i) => {
                let size = [
                    "Agrandir la taille",
                    "Increase Size",
                    "Réduire la taille",
                    "Decrease Size",
                ];
                if !size.contains(&i.label.as_str()) {
                    i.keys.clear();
                }
            }
            Node::Sub { items, .. } | Node::Dyn(items) => strip_keys(items),
            _ => {}
        }
    }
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
    // v1.1 §2.7 item 2: one character, U+2026.
    Some(("…", "… intervalle", "… Range")),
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
            // *Coller* and *Exporter le contenu* on a field not entered
            // act on it.
            if let (Act::Paste | Act::ExportField, Target::Field(f)) = (&a, &t) {
                self.menu_state.field = Some(f.focus);
            }
            self.run_menu(ctx, a);
        }
    }

    /// The menu of `t` (APP-10 §2), with no shortcut but *Corps* ›
    /// *Agrandir la taille* / *Réduire la taille*'s (v1.1 §2.7 item 4).
    pub(crate) fn context_items(&mut self, ctx: &egui::Context, t: &Target) -> Vec<Node> {
        let mut v = self.context_nodes(ctx, t);
        strip_keys(&mut v);
        limit(&|a| self.may_do(a), &mut v);
        v
    }

    fn context_nodes(&mut self, ctx: &egui::Context, t: &Target) -> Vec<Node> {
        match t {
            Target::Field(f) if self.mode() == Mode::Find => self.find_field_items(ctx, f),
            Target::Field(f) => self.field_items(ctx, f),
            Target::Record => self.record_items(),
            Target::Request => {
                let mut r = self.requests_menu();
                vec![
                    it("Copier requête", "Copy Request", "", true, Act::CopyRequest),
                    Sep,
                    cmd!(r, Act::NewRequest),
                    cmd!(r, Act::DuplicateRequest),
                    cmd!(r, Act::DeleteRequest),
                ]
            }
            Target::Object { field } => self.object_items(ctx, *field),
            // v1.1 §2.7 item 3: *Elément* on the part right-clicked.
            Target::Part(n) => {
                vec![
                    it("Elément…", "Part…", "", true, Act::EditPart(*n)),
                    Sep,
                    Sep,
                    Sep,
                    colors("Couleur de fond", "Fill Color"),
                ]
            }
            Target::Background => {
                let (mut e, mut lay) = (self.edit_menu(ctx), self.layouts_menu());
                vec![
                    on_if(cmd!(e, Act::Paste), can_paste(true)),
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

    /// Cut, Copy, Paste as the Edit menu has them: Cut and Copy on field
    /// `f` only when it is the one being edited, with a selection; Paste
    /// unless the clipboard is empty (v1.1 §2.7 item 5).
    fn clipboard_items(&mut self, ctx: &egui::Context, f: &FieldTarget) -> [Node; 3] {
        let entered = self.menu_state.field.is_some_and(|x| x.id == f.focus.id);
        let selected = entered && self.menu_state.selection.is_some_and(|s| !s.is_empty());
        let mut e = self.edit_menu(ctx);
        let on = !f.unstored_calc && can_paste(entered);
        let paste = it("Coller", "Paste", "", on, Act::Paste);
        [
            on_if(cmd!(e, Act::Cut), selected),
            on_if(cmd!(e, Act::Copy), selected),
            paste,
        ]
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
        // The Format menu's commands (APP-11 §2.1: greyed with the field
        // not entered); no size is checked, the current one listed last
        // (v1.1 §2.7 item 6).
        let fmt = |fr: &str, en: &str| {
            let mut v = items_of(self.format_menu(ctx), &l(fr, en));
            for n in &mut v {
                if let Node::Item(i) = n {
                    i.on &= entered;
                    i.checked &= entered && en != "Size";
                }
            }
            v
        };
        let mut size = fmt("Taille", "Size");
        let style = fmt("Style", "Style");
        let color = fmt("Couleur de texte", "Text Color");
        if !matches!(size.last(), Some(Node::Item(i)) if i.label.ends_with(" pt")) {
            size.push(item(format!("{} pt", f.size), "", false, Act::None));
        }
        let mut ins = self.insert_menu(ctx);
        let insert = vec![
            cmd!(ins, Act::InsertNow(_)),
            cmd!(ins, Act::InsertNow(_)),
            cmd!(ins, Act::InsertNow(_)),
        ];
        let mut insert = insert;
        if !f.global {
            insert.extend([Sep, cmd!(ins, Act::FromIndex)]);
        }
        // A field of another occurrence sorts by its related key, and is
        // not searched from (🔸: greyed; the step takes the layout's own).
        let here = self.occ().is_some_and(|o| o.0 == f.to);
        let key = if here {
            f.field
        } else {
            engine::related_key(f.to, f.field)
        };
        let browse = self.mode() == Mode::Browse;
        let mut lists: Vec<Node> = self
            .doc
            .iter()
            .flat_map(|d| d.db.value_lists.iter().map(move |vl| (d, vl)))
            .map(|(d, vl)| {
                let on = d.db.value_list_access(vl.id) != fmp12::security::NO_ACCESS;
                let act = Act::SortByList(key, vl.id);
                item(vl.name.clone(), "", browse && on, act)
            })
            .collect();
        if lists.is_empty() {
            lists.push(grey(
                "<Aucune liste de valeurs définie>",
                "<No Value Lists Defined>",
                "",
            ));
        }
        let sort = |fr, en, desc| it(fr, en, "", browse, Act::SortBy(key, desc));
        v.extend([
            Sep,
            Sep,
            sub("Corps", "Size", size),
            sub("Style", "Style", style),
            sub("Couleur", "Color", color),
            Sep,
        ]);
        // v1.1 §2.7 item 7: no *Insertion* › on an unstored calculation.
        if !f.unstored_calc {
            v.extend([sub("Insertion", "Insert", insert), Sep]);
        }
        v.extend([
            sort("Trier par ordre croissant", "Sort Ascending", false),
            sort("Trier par ordre décroissant", "Sort Descending", true),
            sub("Trier par liste de valeurs", "Sort by Value List", lists),
            Sep,
            sub("Graphique", "Chart", self.chart_items(&f.name)),
            Sep,
        ]);
        if !f.global {
            let from = fmp12::scripts::FieldRef {
                to: f.to,
                field: f.field,
                repetition: (f.focus.record)
                    .map_or(1, |r| fmp12::schema::split_rep_key(r.2).1 as u16),
            };
            let find = |fr, en, how| it(fr, en, "", here, Act::MatchField(from, how));
            v.extend([
                find(
                    "Rechercher les enregistrements correspondants",
                    "Find Matching Records",
                    0,
                ),
                find("Restreindre ensemble trouvé", "Constrain Found Set", 2),
                find("Développer Ensemble trouvé", "Extend Found Set", 3),
                Sep,
            ]);
        }
        v.push(it(
            "Exporter le contenu de rubrique…",
            "Export Field Contents…",
            "",
            browse,
            Act::ExportField,
        ));
        v
    }

    /// *Rechercher les enregistrements correspondants* and the two after
    /// it: the Find Matching Records step on field `f` of the current
    /// record, `how` its choice (0 replace, 2 constrain, 3 extend).
    pub(crate) fn find_matching(&mut self, f: fmp12::scripts::FieldRef, how: u16) {
        use fmstore::scripts::{ObjRef, encode_ref};
        let Ok(r) = encode_ref(Some(ObjRef::Field(f.into())), 0) else {
            return;
        };
        let mut step = fmp12::scripts::Step::new(FIND_MATCHING);
        step.arg = how;
        step.raw = vec![0; 28];
        step.raw[6..16].copy_from_slice(&r);
        step.raw[18..20].copy_from_slice(&f.repetition.to_be_bytes());
        self.start_run(move |e, h| e.start_step(h, &step));
    }

    /// *Copier requête* (§2.3): the request's criteria as Copy Record
    /// copies a record's values (SCR-12 §2.8). 🔸 what FileMaker copies.
    pub(crate) fn copy_request(&mut self) {
        let table = self.table();
        let Some(d) = self.doc.as_ref() else { return };
        let Some(lay) = d.layouts.get(self.layout) else {
            return;
        };
        let columns = lay
            .objects
            .iter()
            .filter(|o| o.kind == fmp12::layouts::kind::FIELD)
            .filter_map(|o| {
                let (to, f, _) = o.field?;
                let to = (to & 0xFFF) as u32;
                let own = d.db.table_of(to).map(|t| t.id) == table;
                let key = match own {
                    true => f as u32,
                    false => engine::related_key(to, f as u32),
                };
                let text = self.request.get(&key).cloned().unwrap_or_default();
                Some(((lay.absolute(o).top, 0.0), vec![text]))
            })
            .collect();
        let text = fmstore::runtime::editsteps::record_copy(columns);
        self.m5.clip = None;
        if let Some(e) = self.engine.as_mut() {
            e.clipboard = Some(text);
        }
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
        let mut mail = cmd!(file, Act::Mail);
        if let Node::Item(i) = &mut mail {
            i.label = l("Envoyer courrier…", "Send Mail…");
        }
        vec![
            it(
                "Copier enregistrement",
                "Copy Record",
                "",
                true,
                Act::CopyRecord,
            ),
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
                    cmd!(file, Act::Snapshot),
                ],
            ),
            Sep,
            mail,
        ]
    }

    /// §2.4: a field object (`field`) or a text object, in Layout mode.
    fn object_items(&mut self, ctx: &egui::Context, field: bool) -> Vec<Node> {
        let (mut e, mut fmt) = (self.edit_menu(ctx), self.format_menu(ctx));
        let mut v = vec![
            cmd!(e, Act::Cut),
            cmd!(e, Act::Copy),
            on_if(cmd!(e, Act::Paste), can_paste(true)),
            Sep,
            sub(
                "Orientation du texte (Z)",
                "Orientation",
                orientation_items(self.designer.as_ref(), self.app15.orientation),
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
            // (Greyed here on a field, unlike in Format: C08, VIS-16 §4.)
            on_if(cmd!(fmt, Act::ButtonSetup), !field),
            Sep,
            fr(cmd!(fmt, Act::Conditional), "Mise en forme conditionnelle…"),
        ]);
        if field {
            v.push(cmd!(fmt, Act::SetTriggers));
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

/// APP-10's test vectors C01–C17 on a file like the analyst's `CP`, the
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
        // FileMaker's default anchors (LAY-06 §2.1).
        for o in &mut lay.objects {
            o.options = fmp12::layouts::anchor::LEFT | fmp12::layouts::anchor::TOP;
        }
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

    /// On a Mac a Control-click opens the field's menu, and does not enter
    /// the field; elsewhere it stays a click.
    #[test]
    fn control_click_is_a_macs_right_click() {
        use egui::Modifiers as M;
        use egui::os::OperatingSystem::{Mac, Windows};
        for (os, held) in [
            (Mac, M::CTRL),
            (Mac, M::NONE),
            (Windows, M::CTRL | M::COMMAND),
        ] {
            let (mut h, ..) = harness();
            h.ctx.set_os(os);
            h.ctx.add_plugin(ControlClick::default());
            let pos = at(&h, "CP::sE");
            h.hover_at(pos);
            // (Control is let go before the button.)
            for (pressed, modifiers) in [(true, held), (false, M::NONE)] {
                h.event(egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers,
                });
            }
            h.run_steps(2);
            let menu = egui::Popup::is_any_open(&h.ctx);
            let entered = h.ctx.memory(|m| m.focused().is_some());
            let right = (os, held) == (Mac, M::CTRL);
            assert_eq!((menu, entered), (right, !right), "{os:?} {held:?}");
        }
    }

    /// Clicks the menu's item `label` (the last node of that name: a
    /// toolbar button may share it, the menu items showing no shortcut).
    fn click_item(h: &mut Harness<'_, App>, label: &str) {
        h.query_all_by_label(label).last().unwrap().click();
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

    /// The items showing a shortcut, submenus included.
    fn shortcuts(nodes: &[Node]) -> Vec<String> {
        let mut v = Vec::new();
        for n in nodes {
            match n {
                Node::Item(i) if !i.keys.is_empty() => v.push(i.label.clone()),
                Node::Sub { items, .. } | Node::Dyn(items) => v.extend(shortcuts(items)),
                _ => {}
            }
        }
        v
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
        "Rechercher les enregistrements correspondants",
        "Restreindre ensemble trouvé",
        "Développer Ensemble trouvé",
        "—",
        "Exporter le contenu de rubrique…",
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
        // v1.1 §2.7 item 6: the size right after Autre…, not checked.
        assert_eq!(size[size.len() - 2], "Autre… (gris)");
        assert!(size.last().unwrap().ends_with(" pt (gris)"), "{size:?}");
        let checked = |nodes: &[Node]| {
            nodes.iter().any(|n| match n {
                Node::Sub { label, items, .. } if label == "Corps" => items
                    .iter()
                    .any(|x| matches!(x, Node::Item(i) if i.checked)),
                _ => false,
            })
        };
        assert!(!checked(&m));
        // v1.1 §2.7 item 4: the only shortcuts.
        assert_eq!(
            shortcuts(&m),
            strs(&["Agrandir la taille", "Réduire la taille"])
        );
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
        let vals: Vec<String> = app.found[&app.on(t)]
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
        // (v1.1 §2.7 item 5: the tests' clipboard is empty.)
        assert_eq!(
            &r[1..4],
            strs(&["Couper", "Copier", "Coller (gris)"]).as_slice()
        );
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

    /// sE's values in the found set, in order.
    fn found(h: &Harness<'_, App>, t: u32, se: u32) -> Vec<String> {
        let app = h.state();
        let d = app.doc.as_ref().unwrap();
        app.found[&app.on(t)]
            .iter()
            .map(|&r| d.db.value_rep(t, r, se, 1).to_text())
            .collect()
    }

    /// Items 12–14 from the menu: the record's value finds its like, then
    /// extends and constrains the found set.
    #[test]
    fn find_from_a_field() {
        let (mut h, t, se) = harness();
        // Find: from « b » and « a » to « b ».
        let p = at(&h, "CP::sE");
        right_click(&mut h, p);
        click_item(&mut h, "Rechercher les enregistrements correspondants");
        assert_eq!(found(&h, t, se), ["b"]);
        // On « a » alone, once « b » was typed over it: extended.
        h.state_mut().show_all();
        let o = h.state().on(t);
        h.state_mut().found.insert(o, vec![1]);
        h.state_mut()
            .doc
            .as_mut()
            .unwrap()
            .db
            .set_values(t, 1, &[(se, "b".into())]);
        h.run_steps(2);
        let p = at(&h, "CP::sE");
        right_click(&mut h, p);
        click_item(&mut h, "Développer Ensemble trouvé");
        assert_eq!(found(&h, t, se), ["b", "b"]);
        // Constrained to the current record's value.
        h.state_mut()
            .doc
            .as_mut()
            .unwrap()
            .db
            .set_values(t, 1, &[(se, "a".into())]);
        h.run_steps(2);
        let p = at(&h, "CP::sE");
        right_click(&mut h, p);
        click_item(&mut h, "Restreindre ensemble trouvé");
        assert_eq!(found(&h, t, se), ["b"]);
        assert_eq!(h.state().error, None);
    }

    /// Item 10: a value list's order, z before a before b.
    #[test]
    fn sort_by_a_value_list() {
        let (mut h, t, se) = harness();
        let app = h.state_mut();
        let d = app.doc.as_mut().unwrap();
        let list = fmp12::valuelists::Source::Custom("z\ra\rb".into());
        d.db.add_value_list(&mut d.file, "VL", &list).unwrap();
        h.run_steps(2);
        assert_eq!(found(&h, t, se), ["b", "a"]);
        let p = at(&h, "CP::sE");
        right_click(&mut h, p);
        let m = menu(&mut h);
        assert_eq!(sub_rows(&m, "Trier par liste de valeurs"), ["VL"]);
        h.get_by_label("Trier par liste de valeurs").click();
        h.run_steps(2);
        h.get_by_label("VL").click();
        h.run_steps(2);
        assert_eq!(found(&h, t, se), ["a", "b"]);
    }

    /// Item 15 on a field not entered, and Edit › Export Field Contents
    /// with it entered (APP-15 §2.5): its text in the file chosen, as the
    /// step writes it.
    #[test]
    fn export_a_text_field() {
        let (mut h, ..) = harness();
        let dir = tempdir("text");
        let to = dir.join("sE.txt");
        crate::launch::SAVE_AS.with(|p| *p.borrow_mut() = Some(to.clone()));
        let p = at(&h, "CP::sE");
        right_click(&mut h, p);
        click_item(&mut h, "Exporter le contenu de rubrique…");
        assert_eq!(std::fs::read(&to).unwrap(), [0xFF, 0xFE, b'b', 0]);
        std::fs::remove_dir_all(&dir).unwrap();
        h.get_by_label("CP::sE").click();
        h.run_steps(2);
        let ctx = h.ctx.clone();
        let mut e = h.state_mut().edit_menu(&ctx);
        let n = cmd!(e, Act::ExportField);
        assert!(matches!(n, Node::Item(i) if i.on));
    }

    fn tempdir(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("bc_ctx_export_{name}_{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// Items 4–6 on the field entered are the Format menu's commands.
    #[test]
    fn text_commands_on_the_field_entered() {
        let (mut h, t, se) = harness();
        let p = at(&h, "CP::sE");
        h.get_by_label("CP::sE").click();
        h.run_steps(2);
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        h.run_steps(2);
        right_click(&mut h, p);
        let m = menu(&mut h);
        let style = sub_rows(&m, "Style");
        assert_eq!(style[1], "Gras");
        assert!(style.iter().all(|r| !r.ends_with("(gris)")), "{style:?}");
        assert!(sub_rows(&m, "Corps").contains(&"18".to_string()));
        assert_eq!(sub_rows(&m, "Couleur").last().unwrap(), "Autre couleur…");
        h.get_by_label("Style").click();
        h.run_steps(2);
        h.get_by_label("Gras").click();
        h.run_steps(2);
        let d = h.state().doc.as_ref().unwrap();
        assert!(d.db.styled_rep(t, 0, se, 1).is_some(), "bold stored");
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
                "Copier enregistrement",
                "—",
                "Nouvel enregistrement",
                "Dupliquer l'enregistrement",
                "Supprimer l'enregistrement…",
                "—",
                "Trier les enregistrements…",
                "—",
                "Enregistrer/Envoyer en ›",
                "—",
                "Envoyer courrier…",
            ])
        );
        assert_eq!(
            sub_rows(&m, "Enregistrer/Envoyer en"),
            strs(&["Excel…", "PDF…", "Lien snapshot…"])
        );
        click_item(&mut h, "Nouvel enregistrement");
        let d = h.state().doc.as_ref().unwrap();
        assert_eq!(d.db.table(t).unwrap().records.len(), 3);
    }

    /// C04 › *Copier enregistrement*, then Edit › Copy with no field
    /// active (SCR-12 §2.5, §2.8): the record's field objects, top to
    /// bottom, separated by tabs; the text object « gT » adds nothing.
    #[test]
    fn c04_copy_record() {
        let (mut h, ..) = harness();
        let p = empty(&h);
        right_click(&mut h, p);
        click_item(&mut h, "Copier enregistrement");
        let clip = |h: &Harness<'_, App>| h.state().engine.as_ref().unwrap().clipboard.clone();
        assert_eq!(clip(&h).as_deref(), Some("b		"));
        h.state_mut().engine.as_mut().unwrap().clipboard = None;
        assert!(h.state().copy_record_on());
        let ctx = h.ctx.clone();
        h.state_mut().run_menu(&ctx, Act::Copy);
        assert_eq!(clip(&h).as_deref(), Some("b		"));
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
        // C05 (v1.1): 21 entries, 17 operators and 4 separators.
        let ops = sub_rows(&m, "Opérateurs");
        assert_eq!(ops.len(), 21);
        assert_eq!(ops.iter().filter(|o| *o == "—").count(), 4);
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
                "Copier requête",
                "—",
                "Nouvelle requête",
                "Dupliquer la requête",
                "Supprimer la requête (gris)",
            ])
        );
        // Copier requête: the criteria, as Copy Record's values.
        let se = h.state().doc.as_ref().unwrap().db.tables[0].fields.iter();
        let se = se.clone().find(|f| f.name == "sE").unwrap().id;
        h.state_mut().request.insert(se, "=x".into());
        click_item(&mut h, "Copier requête");
        let clip = h.state().engine.as_ref().unwrap().clipboard.clone();
        assert_eq!(clip.as_deref(), Some("=x\t\t"));
        right_click(&mut h, p);
        click_item(&mut h, "Nouvelle requête");
        assert_eq!(h.state().req, 1);
    }

    fn layout_mode(h: &mut Harness<'_, App>) {
        h.state_mut().enter_layout();
        h.run_steps(3);
    }

    const C08: [&str; 20] = [
        "Couper",
        "Copier",
        "Coller (gris)",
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
        "Définir les déclencheurs de script…",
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
        assert!(shortcuts(&m).is_empty(), "{:?}", shortcuts(&m));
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
                "Coller (gris)",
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

    /// C12: Opérateurs › … intervalle inserts one character, U+2026.
    #[test]
    fn c12_range_operator() {
        let (mut h, _, se) = harness();
        find_mode(&mut h);
        let p = at(&h, "CP::sE");
        right_click(&mut h, p);
        h.get_by_label("Opérateurs").click();
        h.run_steps(2);
        h.get_by_label("… intervalle").click();
        h.run_steps(2);
        assert_eq!(
            h.state().request.get(&se).map(String::as_str),
            Some("\u{2026}")
        );
    }

    /// C13: the header's label › Elément…: *Elément* on that part, its
    /// kind picked, the body's greyed.
    #[test]
    fn c13_part_label_edits_that_part() {
        use egui::accesskit::{Role, Toggled};
        use egui_kittest::kittest::NodeT;
        let (mut h, ..) = harness();
        layout_mode(&mut h);
        let p = at(&h, crate::design::part_name(1));
        right_click(&mut h, p);
        h.get_by_label("Elément…").click();
        h.run_steps(3);
        let ds = h.state().designer.as_ref().unwrap();
        assert_eq!(ds.parts_ui.as_ref().and_then(|p| p.selected), Some(0));
        let radio = |label: &str| {
            let n = h
                .query_all_by_label(label)
                .find(|n| n.accesskit_node().role() == Role::RadioButton)
                .unwrap_or_else(|| panic!("no radio {label}"));
            let a = n.accesskit_node();
            (a.is_disabled(), a.toggled() == Some(Toggled::True))
        };
        assert_eq!(radio("En-tête"), (false, true));
        assert_eq!(radio("Corps"), (true, false));
        assert_eq!(radio("Pied de page"), (false, false));
        // Nothing inserted.
        assert_eq!(h.state().designer.as_ref().unwrap().layout.parts.len(), 2);
    }

    /// C14: Coller greyed with an empty clipboard, enabled with content,
    /// in Browse and Layout modes.
    #[test]
    fn c14_paste_follows_the_clipboard() {
        let (mut h, ..) = harness();
        let coller = |h: &mut Harness<'_, App>, p| {
            right_click(h, p);
            let r = rows(&menu(h));
            egui::Popup::close_all(&h.ctx);
            h.run_steps(2);
            r.into_iter().find(|r| r.starts_with("Coller")).unwrap()
        };
        let field = at(&h, "CP::sE");
        for (has, want) in [(false, "Coller (gris)"), (true, "Coller")] {
            crate::fmclip::TEST_HAS_CONTENT.with(|c| c.set(has));
            assert_eq!(coller(&mut h, field), want, "Browse, field");
        }
        layout_mode(&mut h);
        let (obj, bg) = (at(&h, "CP::gT"), empty(&h));
        for (has, want) in [(false, "Coller (gris)"), (true, "Coller")] {
            crate::fmclip::TEST_HAS_CONTENT.with(|c| c.set(has));
            assert_eq!(coller(&mut h, obj), want, "Layout, object");
            assert_eq!(coller(&mut h, bg), want, "Layout, background");
        }
        crate::fmclip::TEST_HAS_CONTENT.with(|c| c.set(false));
    }

    /// C15: an unstored calculation has no Insertion ›.
    #[test]
    fn c15_unstored_calculation() {
        use fmp12::schema::DataType;
        use fmp12::schema_edit::{FieldSpec, FieldType};
        let mut file = fmp12::File::from_bytes(fmp12::schema_edit::new_file("K").unwrap()).unwrap();
        let mut db = engine::Database::load(&file).unwrap();
        let t = db.tables[0].id;
        let mut spec = FieldSpec::calculated("kG", DataType::Text, "\"x\"");
        if let FieldType::Calculated { stored, .. } = &mut spec.field_type {
            *stored = false;
        }
        let kg = db.add_field(&mut file, t, &spec).unwrap();
        let stored = db
            .add_field(
                &mut file,
                t,
                &FieldSpec::calculated("kS", DataType::Text, "1"),
            )
            .unwrap();
        let to = db.occurrences[0].id;
        let info = field_info(&db, to, kg).unwrap();
        assert_eq!(info, ("kG".to_string(), false, true, to));
        assert!(!field_info(&db, to, stored).unwrap().2);
        let (mut h, ..) = harness();
        let target = |unstored_calc| {
            Target::Field(FieldTarget {
                focus: toolbar::Focus {
                    id: egui::Id::NULL.with("kG"),
                    record: Some((t, 0, kg)),
                    find: None,
                },
                field: kg,
                to: 0,
                name: "kG".into(),
                global: false,
                unstored_calc,
                size: 16.0,
            })
        };
        let ctx = h.ctx.clone();
        let with = rows(&h.state_mut().context_items(&ctx, &target(false)));
        let without = rows(&h.state_mut().context_items(&ctx, &target(true)));
        assert!(with.contains(&"Insertion ›".to_string()));
        assert!(!without.iter().any(|r| r.starts_with("Insertion")));
        assert_eq!(without.len(), with.len() - 2);
    }

    /// C15 through the window: a calculation shown on the layout has the
    /// field's menu, not the record's; nothing is inserted or pasted.
    #[test]
    fn c15_right_click_on_a_calculation() {
        use fmp12::schema::DataType;
        use fmp12::schema_edit::FieldSpec;
        let (mut app, t, se) = cp();
        let d = app.doc.as_mut().unwrap();
        let spec = FieldSpec::calculated("kG", DataType::Text, "sE & \"!\"");
        let kg = d.db.add_field(&mut d.file, t, &spec).unwrap();
        let lay = &mut d.layouts[app.layout];
        let mut o = lay.objects[0].clone();
        o.id = 300;
        o.bounds.top += 200.0;
        o.bounds.bottom += 200.0;
        o.field = o.field.map(|f| (f.0, u64::from(kg), 1));
        lay.objects.push(o);
        let mut h = harness_for(app);
        i18n::set_french(Some(true));
        h.run_steps(3);
        let p = at(&h, "CP::sE") + egui::vec2(0.0, 200.0);
        right_click(&mut h, p);
        let r = rows(&menu(&mut h));
        assert_eq!(
            r[..3],
            strs(&["Couper (gris)", "Copier (gris)", "Coller (gris)"])
        );
        assert!(!r.iter().any(|x| x.starts_with("Insertion")), "{r:?}");
        click_item(&mut h, "Trier par ordre croissant");
        assert_eq!(found(&h, t, se), ["a", "b"]);
        let p = at(&h, "CP::sE") + egui::vec2(0.0, 200.0);
        right_click(&mut h, p);
        click_item(&mut h, "Rechercher les enregistrements correspondants");
        // (« a » stays the current record of the sorted set.)
        assert_eq!(found(&h, t, se).len(), 1);
    }

    /// Table view: a cell has the field's menu, for the row clicked.
    #[test]
    fn table_view_cell() {
        let (mut h, t, se) = harness();
        h.state_mut().set_view(View::Table);
        h.run_steps(3);
        // The second row's cell under the header sE. (On a Mac the rows are
        // lower.)
        let p = at(&h, "sE") + egui::vec2(0.0, 38.0);
        right_click(&mut h, p);
        assert_eq!(rows(&menu(&mut h)), strs(&C01));
        click_item(&mut h, "Rechercher les enregistrements correspondants");
        assert_eq!(found(&h, t, se), ["a"]);
    }

    /// Table view: the cell entered, its text selected, has the entered
    /// field's menu on the first right-click; Ctrl+Z still undoes there.
    #[test]
    fn table_view_cell_entered() {
        let (mut h, t, se) = harness();
        h.state_mut().set_view(View::Table);
        h.run_steps(3);
        let p = at(&h, "sE") + egui::vec2(0.0, 12.0 + 11.0);
        h.hover_at(p);
        for pressed in [true, false] {
            h.event(egui::Event::PointerButton {
                pos: p,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            });
        }
        h.run_steps(2);
        let value = |h: &Harness<'_, App>| {
            let d = h.state().doc.as_ref().unwrap();
            d.db.value(t, 0, se).to_text()
        };
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        h.event(egui::Event::Text("bac".into()));
        h.run_steps(2);
        assert_eq!(value(&h), "bac");
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
        h.run_steps(3);
        assert_eq!(value(&h), "b", "undone");
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        h.run_steps(2);
        let ctx = h.ctx.clone();
        let mut e = h.state_mut().edit_menu(&ctx);
        assert!(matches!(cmd!(e, Act::ExportField), Node::Item(i) if i.on));
        right_click(&mut h, p);
        let m = menu(&mut h);
        let r = rows(&m);
        assert!(r.contains(&"Couper".to_string()), "{r:?}");
        assert!(r.contains(&"Copier".to_string()), "{r:?}");
        assert_eq!(sub_rows(&m, "Style")[1], "Gras");
    }

    /// `harness` in Table view, with field `spec` on the layout too.
    fn with_field(spec: &fmp12::schema_edit::FieldSpec) -> (Harness<'static, App>, u32, u32, u32) {
        let (mut app, t, se) = cp();
        let d = app.doc.as_mut().unwrap();
        let f = d.db.add_field(&mut d.file, t, spec).unwrap();
        let lay = &mut d.layouts[app.layout];
        let mut o = lay.objects[0].clone();
        o.id = 300;
        o.bounds.top += 200.0;
        o.bounds.bottom += 200.0;
        o.field = o.field.map(|x| (x.0, u64::from(f), 1));
        lay.objects.push(o);
        let mut h = harness_for(app);
        i18n::set_french(Some(true));
        h.state_mut().set_view(View::Table);
        h.run_steps(3);
        (h, t, se, f)
    }

    /// Table view, C15: a calculation's cell has the field's menu.
    #[test]
    fn table_view_calculation() {
        use fmp12::schema::DataType;
        use fmp12::schema_edit::FieldSpec;
        let (mut h, t, se, _) =
            with_field(&FieldSpec::calculated("kG", DataType::Text, "sE & \"!\""));
        let p = at(&h, "kG") + egui::vec2(0.0, 38.0);
        right_click(&mut h, p);
        let r = rows(&menu(&mut h));
        assert!(!r.iter().any(|x| x.starts_with("Insertion")), "{r:?}");
        click_item(&mut h, "Rechercher les enregistrements correspondants");
        assert_eq!(found(&h, t, se), ["a"]);
    }

    /// Table view: a container's cell has the container's menu, not the
    /// text's, and exporting a container writes its own bytes, never its
    /// name.
    #[test]
    fn container_exported_as_its_file() {
        use fmp12::schema::DataType;
        use fmp12::schema_edit::FieldSpec;
        let (mut h, t, _, pic) = with_field(&FieldSpec::new("pic", DataType::Container));
        let p = at(&h, "pic") + egui::vec2(0.0, 12.0 + 11.0);
        right_click(&mut h, p);
        let text = h.ctx.data(|d| d.get_temp::<Target>(target_id()));
        assert!(text.is_none(), "text menu on a container");
        h.get_by_label(crate::tr("Insert Picture or File…"));
        let dir = tempdir("pic");
        let to = dir.join("out.png");
        crate::launch::SAVE_AS.with(|p| *p.borrow_mut() = Some(to.clone()));
        let app = h.state_mut();
        let db = &mut app.doc.as_mut().unwrap().db;
        db.insert_file(t, 0, pic, 1, "photo.png", b"PNGDATA".to_vec());
        app.menu_state.field = Some(toolbar::Focus {
            id: egui::Id::NULL.with("pic"),
            record: Some((t, 0, pic)),
            find: None,
        });
        let ctx = egui::Context::default();
        app.run_menu(&ctx, Act::ExportField);
        assert_eq!(std::fs::read(&to).unwrap(), b"PNGDATA");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// C16: sE being edited, a right-click on gT leaves sE and enters gT;
    /// the menu is gT's, as not entered (Couper greyed); the focus stays
    /// in gT when it closes.
    #[test]
    fn c16_right_click_another_field() {
        let (mut h, ..) = harness();
        h.get_by_label("CP::sE").click();
        h.run_steps(2);
        h.event(egui::Event::Text("abc".into()));
        h.run_steps(2);
        let p = at(&h, "CP::gT");
        right_click(&mut h, p);
        let m = menu(&mut h);
        let t = h.ctx.data(|d| d.get_temp::<Target>(target_id())).unwrap();
        let Target::Field(f) = t else {
            panic!("not a field: {t:?}")
        };
        assert_eq!(f.name, "gT");
        assert_eq!(
            &rows(&m)[..2],
            strs(&["Couper (gris)", "Copier (gris)"]).as_slice()
        );
        assert_eq!(h.ctx.memory(|m| m.focused()), Some(f.focus.id));
        egui::Popup::close_all(&h.ctx);
        h.run_steps(2);
        assert_eq!(h.ctx.memory(|m| m.focused()), Some(f.focus.id));
    }

    /// C17: after Ignorer tout, the word brings up no Orthographes
    /// suggérées ›.
    #[test]
    fn c17_ignore_all() {
        let (mut h, ..) = harness();
        crate::spelling_ui::set_main(Some(fmstore::spelling::WordList::parse("bac\nab\n")));
        let field = at(&h, "CP::sE");
        h.get_by_label("CP::sE").click();
        h.run_steps(2);
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        h.event(egui::Event::Text("zzqxwv".into()));
        h.run_steps(2);
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        h.run_steps(2);
        right_click(&mut h, field);
        let first = rows(&menu(&mut h));
        assert_eq!(first[0], "Orthographes suggérées ›");
        // Without a main dictionary every word would have them.
        crate::spelling_ui::set_main(None);
        assert_eq!(rows(&menu(&mut h))[0], "Couper");
        crate::spelling_ui::set_main(Some(fmstore::spelling::WordList::parse("bac\nab\n")));
        let ctx = h.ctx.clone();
        h.state_mut()
            .run_menu(&ctx, Act::SpellIgnore("zzqxwv".into()));
        egui::Popup::close_all(&h.ctx);
        h.run_steps(2);
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        h.run_steps(2);
        right_click(&mut h, field);
        let again = rows(&menu(&mut h));
        crate::spelling_ui::set_main(None);
        assert_eq!(again[0], "Couper", "{again:?}");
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
