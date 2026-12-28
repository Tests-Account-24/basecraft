//! *Inspecteur d'accessibilité* (APP-13 v1.3.1 §2.6): the label link, the
//! title and the help of the object selected.

use std::collections::BTreeMap;

use eframe::egui;
use fmp12::layouts::LayoutObject;

use super::controls_ui::CalcEdit;
use super::objects::{calc_text, compile};
use super::panes::t;
use super::{Action, Designer, kind};
use crate::Doc;
use crate::fr_names;
use crate::wpf::{self, INK, at};

/// *Titre* or *Aide* of an object.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Slot {
    Title,
    Help,
}

impl Slot {
    fn get(self, o: &LayoutObject) -> Option<&Vec<u8>> {
        match self {
            Slot::Title => o.acc_title.as_ref(),
            Slot::Help => o.acc_help.as_ref(),
        }
    }

    fn set(self, o: &mut LayoutObject, calc: Option<Vec<u8>>) {
        match self {
            Slot::Title => o.acc_title = calc,
            Slot::Help => o.acc_help = calc,
        }
    }
}

/// The inspector's editing state.
#[derive(Default)]
pub(super) struct State {
    /// Text typed and not stored yet; true: refused, it stays in its box.
    typed: BTreeMap<(u64, Slot), (String, bool)>,
    /// The box that had the keyboard in the last pass.
    focus: Option<Slot>,
    /// « Sélectionner un objet étiquette »: the object to link.
    pick: Option<u64>,
    /// The pencil's « Calcul ».
    calc: Option<((u64, Slot), CalcEdit)>,
    alert: Option<&'static str>,
}

const NO_TABLE: &str = "La table indiquée est introuvable.";

/// The compiler's message `fr` (CAL-01 §2.5) in the UI's language.
/// ponytail: only this inspector's; the compiler's are French everywhere.
fn message(fr: &str) -> &'static str {
    let all = [
        (NO_TABLE, "The specified table cannot be found."),
        (
            "Il manque des paramètres dans cette fonction.",
            "There are too few parameters in this function.",
        ),
        (
            "Il y a trop de paramètres dans cette fonction.",
            "There are too many parameters in this function.",
        ),
        (
            "Fin de calcul non conforme.",
            "Unexpected end of calculation.",
        ),
        (
            "Entrez ici un nombre, une constante de texte, un nom de rubrique ou “(”.",
            "A number, text constant, field name or “(” is expected here.",
        ),
        (
            "La fin de ce commentaire est incorrecte.",
            "This comment is not properly terminated.",
        ),
        (
            "Cette constante de texte ne se termine pas par un guillemet.",
            "This text constant does not end with a quotation mark.",
        ),
        (
            "Il y a plus de “)” que de “(” ou plus de “(” que de “)”.",
            "There are not as many “(” as “)”.",
        ),
        (
            "Cette fonction n'existe pas.",
            "This function cannot be found.",
        ),
        (
            "Entrez ici un opérateur (+, -, *, …).",
            "An operator (+, -, *, …) is expected here.",
        ),
        (
            "Ce paramètre est incorrect pour la fonction OBTENIR.",
            "This parameter is not valid for the Get function.",
        ),
        (
            "Impossible d'évaluer ce nombre.",
            "This number cannot be evaluated.",
        ),
    ];
    let (f, e) = all.into_iter().find(|m| m.0 == fr).unwrap_or((
        "Ce calcul n'est pas valide.",
        "This calculation is not valid.",
    ));
    if crate::i18n::french() { f } else { e }
}

/// `text` typed in a box, as stored: nothing for an empty box, a valid
/// formula as it is, text refused for an unknown name as a text constant
/// (a bare field name is one: the box has no table context); `Err`: the
/// alert's message.
fn typed_calc(doc: &Doc, text: &str) -> Result<Option<Vec<u8>>, &'static str> {
    if text.trim().is_empty() {
        return Ok(None);
    }
    let src = fr_names::english(text);
    let e = match super::objects::names(doc).compile_typed(&src) {
        Ok(c) => return Ok(Some(c.0)),
        Err(e) => e,
    };
    let part: String = src.chars().skip(e.at).take(e.len).collect();
    if e.message == NO_TABLE && !part.contains("::") {
        let text = crate::manage_db::quote(text);
        return compile(doc, &text).map(Some).map_err(|_| message(""));
    }
    Err(message(&e.message))
}

impl Designer {
    /// Whether a box holds text to store ([`Designer::store_accessibility`]).
    pub(super) fn accessibility_typed(&self) -> bool {
        self.extra.a11y.typed.values().any(|x| !x.1)
    }

    /// Stores what was typed in the boxes and not refused yet, but for
    /// object `keep`'s (still being typed).
    pub(super) fn store_accessibility(&mut self, doc: &Doc, keep: Option<u64>) {
        let keys: Vec<_> = (self.extra.a11y.typed.iter())
            .filter(|(k, v)| !v.1 && Some(k.0) != keep)
            .map(|(k, _)| *k)
            .collect();
        for k in keys {
            self.leave_box(doc, k);
        }
    }

    /// Box `key` is left: its text stored, or the alert.
    fn leave_box(&mut self, doc: &Doc, key: (u64, Slot)) {
        let Some((text, _)) = self.extra.a11y.typed.remove(&key) else {
            return;
        };
        match typed_calc(doc, &text) {
            Ok(calc) => self.set_accessibility(key, calc),
            Err(m) => {
                self.extra.a11y.typed.insert(key, (text, true));
                self.extra.a11y.alert = Some(m);
            }
        }
    }

    fn set_accessibility(&mut self, (id, slot): (u64, Slot), calc: Option<Vec<u8>>) {
        if self.object(id).is_none_or(|o| slot.get(o) == calc.as_ref()) {
            return;
        }
        self.checkpoint_as(Action::Format);
        if let Some(o) = self.object_mut(id) {
            slot.set(o, calc);
        }
    }

    fn set_label(&mut self, id: u64, label: Option<u64>) {
        if self.object(id).is_none_or(|o| o.label_key == label) {
            return;
        }
        self.checkpoint_as(Action::Format);
        if let Some(o) = self.object_mut(id) {
            o.label_key = label;
        }
    }

    /// The text object `o` is linked to, when the layout has it.
    fn label_of(&self, o: &LayoutObject) -> Option<&LayoutObject> {
        self.object(o.label_key?)
    }

    /// A click at `p` while the inspector waits for a label: true when it
    /// linked the text object there (the selection stays).
    /// 🔸 Any other click ends the wait and is an ordinary one.
    pub(super) fn pick_label(&mut self, p: egui::Pos2) -> bool {
        let Some(id) = self.extra.a11y.pick.take() else {
            return false;
        };
        let text = self
            .hit_inner(p)
            .filter(|x| *x != id)
            .filter(|x| self.object(*x).is_some_and(|o| o.kind == kind::TEXT));
        if text.is_none() || !self.sel.iter().eq([&id]) {
            return false;
        }
        self.set_label(id, text);
        true
    }

    /// Links to text objects no longer on the layout go when it is saved:
    /// a new object could get the identifier.
    pub(super) fn drop_dead_labels(&mut self) {
        let ids: std::collections::BTreeSet<u64> =
            self.layout.objects.iter().map(|o| o.id).collect();
        for o in &mut self.layout.objects {
            o.label_key = o.label_key.filter(|k| ids.contains(k));
        }
    }

    /// The inspector's three rows; `ui`: its client area.
    pub(super) fn accessibility_rows(&mut self, ui: &mut egui::Ui, doc: &Doc) {
        // VIS-99: 243 × 120 px, Segoe UI 9 px as the Inspector.
        wpf::set_face(ui.ctx(), "Segoe UI", "Segoe UI", 9.0);
        let o = wpf::origin(ui);
        let caption = |ui: &egui::Ui, r: [f32; 4], s: &str| {
            wpf::text_in(ui, at(o, r), s, s, INK);
        };
        let mut sel = self.sel.iter().copied();
        let one = sel.next().filter(|_| self.sel.len() == 1);
        let obj = one.and_then(|id| self.object(id)).cloned();
        let several = self.sel.len() > 1;
        if self.extra.a11y.pick != one {
            self.extra.a11y.pick = None;
        }
        caption(ui, [6.0, 45.0, 38.0, 12.0], t("A11y label"));
        self.label_row(ui, doc, obj.as_ref(), several);
        // 🔸 What the « ? » button does is not known.
        let r = at(o, [204.0, 42.0, 23.0, 18.0]);
        wpf::button(ui, r, "...", obj.is_some(), false);

        let (mut focus, mut pencil) = (None, None);
        for (slot, name, edit, y, h) in [
            (Slot::Title, "A11y title", "Edit title", 67.0, 18.0),
            (Slot::Help, "A11y help", "Edit help", 90.0, 39.0),
        ] {
            caption(ui, [24.0, y, 29.0, 12.0], t(name));
            let key = obj.as_ref().map(|x| (x.id, slot));
            let typed = key.and_then(|k| self.extra.a11y.typed.get(&k));
            let mut s = match (typed, &obj) {
                (Some(x), _) => x.0.clone(),
                (None, Some(x)) => slot
                    .get(x)
                    .map(|c| fr_names::display(&calc_text(doc, c)))
                    .unwrap_or_default(),
                _ if several => t("Multiple selections").into(),
                _ => String::new(),
            };
            let on = obj.is_some();
            let r = at(o, [49.0, y, 150.0, h]);
            let resp = wpf::text_box(ui, r, &mut s, t(name), on);
            if resp.has_focus() && ui.input(|i| i.focused) {
                focus = Some(slot);
            }
            if let Some(k) = key.filter(|_| resp.changed()) {
                self.extra.a11y.typed.insert(k, (s.clone(), false));
            }
            let r = at(o, [204.0, y, 23.0, 18.0]);
            let b = ui.push_id(name, |ui| wpf::button(ui, r, "...", on, false));
            if crate::chrome::named(b.inner, t(edit)).clicked() {
                pencil = key.map(|k| (k, s));
            }
        }
        wpf::plain_face(ui.ctx());
        let was = std::mem::replace(&mut self.extra.a11y.focus, focus);
        if let Some((k, s)) = pencil {
            self.extra.a11y.typed.remove(&k);
            let to = (self.layout.table_occurrence & 0xFFF) as u32;
            self.extra.a11y.calc = Some((k, (s, to, String::new())));
        }
        // A box is checked when it is left; one refused again each time
        // the keyboard leaves the inspector.
        if let (Some(id), Some(slot)) = (one, was)
            && focus != was
            && self.extra.a11y.calc.is_none()
        {
            self.leave_box(doc, (id, slot));
            if focus.is_none() && self.extra.a11y.alert.is_none() {
                self.leave_box(doc, (id, Slot::Title));
                self.leave_box(doc, (id, Slot::Help));
            }
        }
    }

    /// *Etiquette*: the label's text after an « × » that removes the link,
    /// else the button that waits for a click on a text object.
    fn label_row(&mut self, ui: &egui::Ui, doc: &Doc, obj: Option<&LayoutObject>, several: bool) {
        let label = obj.and_then(|x| self.label_of(x));
        let picking = self.extra.a11y.pick.is_some();
        let mut s = match label {
            _ if several => t("Multiple selections").into(),
            _ if picking => t("Select a label object").into(),
            Some(l) => {
                let to = (self.layout.table_occurrence & 0xFFF) as u32;
                let s = doc
                    .db
                    .merge_names(l.text.as_deref().unwrap_or_default(), to);
                s.replace(['\r', '\n'], " ")
            }
            None => t("Click to select...").to_string(),
        };
        if wpf::width(ui, &s) > 128.0 {
            while s.pop().is_some() && wpf::width(ui, &s) > 120.0 {}
            s.push('…');
        }
        let cross = label.is_some() && !picking;
        let r = at(wpf::origin(ui), [49.0, 42.0, 150.0, 18.0]);
        let b = wpf::icon_button(ui, r, &s, obj.is_some(), [2.0, 0.0], |p, sq| {
            let (c, s) = (sq.center(), egui::Stroke::new(1.0, INK));
            let d = if cross { 3.0 } else { 0.0 };
            p.line_segment(
                [
                    c - egui::vec2(4.0 - d / 3.0, d),
                    c + egui::vec2(4.0 - d / 3.0, d),
                ],
                s,
            );
            p.line_segment(
                [
                    c + egui::vec2(d, -4.0 + d / 3.0),
                    c - egui::vec2(d, -4.0 + d / 3.0),
                ],
                s,
            );
        });
        let Some(id) = obj.map(|x| x.id) else { return };
        if cross {
            let x = egui::Rect::from_min_size(r.min, egui::vec2(18.0, r.height()));
            let x = ui.interact(x, ui.scope_id().with("a11y_unlink"), egui::Sense::click());
            let name = t("Remove label link");
            x.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
            if x.clicked() {
                self.set_label(id, None);
                return;
            }
        }
        if b.clicked() {
            self.extra.a11y.pick = (!picking).then_some(id);
        }
    }

    /// The pencil's « Calcul » (SCH-03 §2.7) and the alert.
    pub(super) fn accessibility_dialogs(&mut self, ctx: &egui::Context, doc: &Doc) {
        if let Some((key, c)) = self.extra.a11y.calc.take() {
            let to = c.1;
            let mut open = Some(c);
            let note = t("A11y calculation note");
            let title = t("Specify Calculation");
            if let Some(text) =
                super::controls_ui::calc_dialog_titled(ctx, doc, &mut open, title, Some(note), None)
            {
                let src = fr_names::english(&text);
                match super::objects::names(doc).compile_typed(&src) {
                    _ if text.trim().is_empty() => self.set_accessibility(key, None),
                    Ok(c) => self.set_accessibility(key, Some(c.0)),
                    Err(e) => {
                        self.extra.a11y.alert = Some(message(&e.message));
                        open = Some((text, to, String::new()));
                    }
                }
            }
            self.extra.a11y.calc = open.map(|c| (key, c));
        }
        if let Some(m) = self.extra.a11y.alert {
            let ok = [("OK", [330.0, 109.0, 60.0, 22.0])];
            let msg = (m, [58.0, 39.0]);
            if wpf::alert(ctx, "a11y_alert", [410.0, 140.0], msg, None, &ok).is_some() {
                self.extra.a11y.alert = None;
            }
        }
    }
}
