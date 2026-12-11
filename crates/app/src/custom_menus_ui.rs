//! SCH-08 v1.4: *Gérer les menus personnalisés*, its *Menus
//! personnalisés* tab: the custom menus, *Créer…* (an empty menu or one
//! started from a standard menu, §2.5) and *Modifier le menu
//! personnalisé* (name, comment, title, *Inclure dans le mode*, §2.6).
//! Each OK writes into the file in memory (`fmstore::menus`).
//!
//! Not here: the *Jeux de menus personnalisés* tab, the item editor
//! (🔸 item actions and shortcuts), *Installer si*.

use eframe::egui::{self, Stroke, StrokeKind::Inside};
use fmstore::menus::{self as mn, StdKind, opt};

use crate::chrome::rgb;
use crate::wpf::{self, INK, ROW_INK, at};
use crate::{App, i18n};

/// UI strings: English keys, French as SCH-08 gives them.
pub fn t(key: &'static str) -> &'static str {
    if !i18n::french() {
        return key;
    }
    match key {
        "Manage Custom Menus" => "Gérer les menus personnalisés",
        "Custom Menus" => "Menus personnalisés",
        "Menu Name" => "Nom de menu",
        "Display Title" => "Titre de l'écran",
        "Create…" => "Créer…",
        "Edit…" => "Modifier…",
        "Start with an empty menu" => "Commencer avec un menu vide",
        "Start with a standard FileMaker menu" => "Commencer avec un menu standard de FileMaker",
        "Edit Custom Menu" => "Modifier le menu personnalisé",
        "Comment:" => "Commentaire :",
        "Menu Title:" => "Titre du menu :",
        "Default:" => "Par défaut :",
        "Override:" => "Ignorer le titre :",
        "Include in mode:" => "Inclure dans le mode :",
        "Browse" => "Utilisation",
        "Find" => "Recherche",
        "Preview" => "Prévisualisation",
        "Menu Items:" => "Eléments de menu :",
        "Cancel" => "Annuler",
        _ => key,
    }
}

/// *Créer…*'s choice: empty, or the standard menu at this place of
/// [`mn::CREATE_LIST`].
#[derive(Clone, Debug)]
struct Create {
    standard: bool,
    pick: usize,
}

/// *Modifier le menu personnalisé* on menu `id`.
#[derive(Clone, Debug)]
struct Edit {
    id: u32,
    base: u32,
    name: String,
    comment: String,
    override_title: bool,
    title: String,
    modes: [bool; 3],
    /// The items as shown: name and shortcut, `-` for a separator.
    items: Vec<String>,
}

#[derive(Clone, Debug, Default)]
struct Dialog {
    /// (id, name, title shown).
    menus: Vec<(u32, String, String)>,
    selected: Option<u32>,
    create: Option<Create>,
    edit: Option<Edit>,
    error: Option<String>,
}

fn dialog_id() -> egui::Id {
    egui::Id::NULL.with("manage_custom_menus")
}

const MODE_BITS: [u32; 3] = [opt::BROWSE, opt::FIND, opt::PREVIEW];

impl App {
    /// Opens *Gérer les menus personnalisés* for the open file.
    pub(crate) fn open_custom_menus(&mut self, ctx: &egui::Context) {
        let mut dlg = Dialog::default();
        self.read_custom_menus(&mut dlg);
        dlg.selected = dlg.menus.first().map(|m| m.0);
        ctx.data_mut(|m| m.insert_temp(dialog_id(), dlg));
    }

    fn read_custom_menus(&self, dlg: &mut Dialog) {
        let Some(d) = self.doc.as_ref() else { return };
        let menus = mn::read_menus(d.file.bytes()).unwrap_or_default();
        dlg.menus = menus
            .values()
            .filter(|m| !m.standard)
            .map(|m| (m.id, m.name.clone(), self.menu_title_text(m)))
            .collect();
    }

    /// The title as the list shows it: the calculation's text, else the
    /// standard menu's name.
    fn menu_title_text(&self, m: &mn::Menu) -> String {
        match (&m.title, self.doc.as_ref()) {
            (Some(c), Some(d)) => crate::design::objects::calc_text(d, &c.source),
            _ => mn::standard_base(m.base())
                .map_or("", |b| b.name)
                .to_string(),
        }
    }

    /// Shows the dialog and its sub-dialogs while it is open.
    pub(crate) fn custom_menus_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut dlg) = ctx.data(|m| m.get_temp::<Dialog>(dialog_id())) else {
            return;
        };
        let title = self.doc.as_ref().map_or(String::new(), |d| {
            format!("{} « {} »", t("Manage Custom Menus"), d.name)
        });
        let mut click = None;
        let shut = wpf::dialog(ctx, "manage_custom_menus", &title, [560.0, 330.0], |ui| {
            click = list(ui, &mut dlg);
        });
        let done = shut || matches!(click, Some(Click::Ok));
        if let (Some(Click::Edit), Some(id)) = (click, dlg.selected) {
            dlg.edit = self.begin_edit(id);
        }
        if dlg.create.is_some() {
            self.create_dialog(ctx, &mut dlg);
        }
        if dlg.edit.is_some() {
            self.edit_dialog(ctx, &mut dlg);
        }
        ctx.data_mut(|m| {
            if done {
                m.remove::<Dialog>(dialog_id());
            } else {
                m.insert_temp(dialog_id(), dlg);
            }
        });
    }

    /// *Créer…*: « Commencer avec un menu standard de FileMaker » chosen
    /// by default (§2.5); only the standard menus whose number is known
    /// can be picked.
    fn create_dialog(&mut self, ctx: &egui::Context, dlg: &mut Dialog) {
        let Some(mut c) = dlg.create.clone() else {
            return;
        };
        let mut ok = None;
        let shut = wpf::dialog(
            ctx,
            "create_custom_menu",
            t("Custom Menus"),
            [380.0, 300.0],
            |ui| {
                let o = wpf::origin(ui);
                if wpf::radio(
                    ui,
                    o,
                    12.0,
                    12.0,
                    t("Start with an empty menu"),
                    !c.standard,
                    true,
                ) {
                    c.standard = false;
                }
                let std = t("Start with a standard FileMaker menu");
                if wpf::radio(ui, o, 12.0, 34.0, std, c.standard, true) {
                    c.standard = true;
                }
                wpf::list_box(ui, at(o, [30.0, 56.0, 338.0, 180.0]), rgb(0xB7D9ED));
                for (i, name) in mn::CREATE_LIST.iter().enumerate() {
                    let known = STD.iter().any(|b| b.name == *name);
                    let rr = at(o, [32.0, 58.0 + 20.0 * i as f32, 334.0, 20.0]);
                    if c.standard && c.pick == i {
                        fill_selected(ui, rr);
                    }
                    let ink = if known && c.standard {
                        ROW_INK
                    } else {
                        wpf::INK_OFF
                    };
                    let hit = wpf::cell(
                        ui,
                        at(o, [36.0, 60.0 + 20.0 * i as f32, 320.0, 15.0]),
                        320.0,
                        name,
                        ink,
                    );
                    if known && c.standard && (hit.clicked() || wpf::row(ui, rr, i).clicked()) {
                        c.pick = i;
                    }
                }
                if wpf::button(ui, at(o, [196.0, 260.0, 80.0, 22.0]), "OK", true, true).clicked() {
                    ok = Some(true);
                }
                if wpf::button(
                    ui,
                    at(o, [288.0, 260.0, 80.0, 22.0]),
                    t("Cancel"),
                    true,
                    false,
                )
                .clicked()
                {
                    ok = Some(false);
                }
            },
        );
        dlg.create = Some(c.clone());
        match ok.or(shut.then_some(false)) {
            Some(true) => {
                dlg.create = None;
                let number = STD
                    .iter()
                    .find(|b| b.name == mn::CREATE_LIST[c.pick])
                    .map(|b| b.number)
                    .filter(|_| c.standard);
                match self.create_custom_menu(number) {
                    Ok(id) => {
                        self.read_custom_menus(dlg);
                        dlg.selected = Some(id);
                        dlg.edit = self.begin_edit(id);
                    }
                    Err(e) => dlg.error = Some(e),
                }
            }
            Some(false) => dlg.create = None,
            None => {}
        }
    }

    /// Creates an empty menu (« Sans titre », title `"Sans titre"`, key
    /// `02` = `3F`) or one started from standard menu `number`.
    fn create_custom_menu(&mut self, number: Option<u32>) -> Result<u32, String> {
        let d = self.doc.as_mut().ok_or("no file")?;
        let (who, st) = (fmp12::save::AUTHOR, fmstore::update::Layout::default());
        let mut b = d.file.bytes().to_vec();
        let id = match number {
            Some(n) => mn::create_menu_from_standard(&mut b, n, who, st),
            None => {
                let title = crate::design::objects::compile(d, "\"Sans titre\"")?;
                let new = mn::NewMenu {
                    name: "Sans titre",
                    comment: "",
                    title: Some(calc(title)),
                    options: mn::encode_options(0, opt::TITLE | opt::STARTED_EMPTY | opt::MODES),
                };
                mn::create_menu(&mut b, &new, who, st)
            }
        }
        .map_err(|e| format!("{e:?}"))?;
        d.db.reload_schema(&mut d.file, b)
            .map_err(|e| e.to_string())?;
        self.menu_state.custom = None;
        self.dirty = true;
        Ok(id)
    }

    fn begin_edit(&self, id: u32) -> Option<Edit> {
        let d = self.doc.as_ref()?;
        let m = mn::read_menus(d.file.bytes()).ok()?.remove(&id)?;
        let base = mn::standard_base(m.base());
        let items = m
            .items
            .iter()
            .map(|i| match (m.std_item(i), i.separator()) {
                (_, true) => "-".to_string(),
                (Some(&(n, k, kind, _)), _) => {
                    let n = n.replace('&', "");
                    match kind {
                        StdKind::Submenu => format!("{n} ▸"),
                        _ if k.is_empty() => n,
                        _ => format!("{n}    {k}"),
                    }
                }
                (None, _) => mn::command_info(i.command())
                    .map_or("<inconnu>".to_string(), |(n, k)| {
                        format!("{}    {k}", n.replace('&', ""))
                    }),
            })
            .collect();
        Some(Edit {
            id,
            base: m.base(),
            name: m.name.clone(),
            comment: m.comment.clone(),
            override_title: m.title.is_some(),
            // §2.5: *Ignorer le titre* offers `"&Edition"`.
            title: match (&m.title, base) {
                (Some(c), _) => crate::design::objects::calc_text(d, &c.source),
                (None, Some(b)) => b.title.to_string(),
                (None, None) => "\"Sans titre\"".to_string(),
            },
            modes: MODE_BITS.map(|b| m.in_mode(b)),
            items,
        })
    }

    /// *Modifier le menu personnalisé*.
    fn edit_dialog(&mut self, ctx: &egui::Context, dlg: &mut Dialog) {
        let Some(mut e) = dlg.edit.clone() else {
            return;
        };
        let mut ok = None;
        let shut = wpf::dialog(
            ctx,
            "edit_custom_menu",
            t("Edit Custom Menu"),
            [520.0, 470.0],
            |ui| {
                let o = wpf::origin(ui);
                wpf::text(ui, o, 12.0, 14.0, t("Menu Name"), INK);
                wpf::text_box(
                    ui,
                    at(o, [130.0, 10.0, 378.0, 22.0]),
                    &mut e.name,
                    "cm_name",
                    true,
                );
                wpf::text(ui, o, 12.0, 44.0, t("Comment:"), INK);
                wpf::text_box(
                    ui,
                    at(o, [130.0, 40.0, 378.0, 22.0]),
                    &mut e.comment,
                    "cm_comment",
                    true,
                );
                wpf::text(ui, o, 12.0, 74.0, t("Menu Title:"), INK);
                // An empty menu has no default title (§2.1: « "<Aucun>" »).
                let default = match mn::standard_base(e.base) {
                    Some(b) => format!("{} \"{}\"", t("Default:"), b.name),
                    None => format!("{} \"<Aucun>\"", t("Default:")),
                };
                if wpf::radio(ui, o, 130.0, 74.0, &default, !e.override_title, e.base != 0) {
                    e.override_title = false;
                }
                if wpf::radio(ui, o, 130.0, 98.0, t("Override:"), e.override_title, true) {
                    e.override_title = true;
                }
                let on = e.override_title;
                wpf::text_box(
                    ui,
                    at(o, [270.0, 94.0, 238.0, 22.0]),
                    &mut e.title,
                    "cm_title",
                    on,
                );
                wpf::text(ui, o, 12.0, 130.0, t("Include in mode:"), INK);
                for (i, (x, label)) in [(130.0, "Browse"), (240.0, "Find"), (350.0, "Preview")]
                    .into_iter()
                    .enumerate()
                {
                    wpf::check(ui, o, x, 130.0, t(label), &mut e.modes[i], true);
                }
                wpf::text(ui, o, 12.0, 160.0, t("Menu Items:"), INK);
                wpf::list_box(ui, at(o, [12.0, 178.0, 496.0, 240.0]), rgb(0xB7D9ED));
                let rows_r = at(o, [14.0, 180.0, 492.0, 236.0]);
                let mut rows_ui = ui.new_child(egui::UiBuilder::new().max_rect(rows_r));
                egui::ScrollArea::vertical()
                    .id_salt("cm_items")
                    .auto_shrink(false)
                    .show(&mut rows_ui, |ui| {
                        for s in &e.items {
                            ui.label(egui::RichText::new(s).color(ROW_INK));
                        }
                    });
                if wpf::button(ui, at(o, [336.0, 432.0, 80.0, 22.0]), "OK", true, true).clicked() {
                    ok = Some(true);
                }
                if wpf::button(
                    ui,
                    at(o, [428.0, 432.0, 80.0, 22.0]),
                    t("Cancel"),
                    true,
                    false,
                )
                .clicked()
                {
                    ok = Some(false);
                }
            },
        );
        dlg.edit = Some(e.clone());
        match ok.or(shut.then_some(false)) {
            Some(true) => match self.apply_menu_edit(&e) {
                Ok(()) => {
                    dlg.edit = None;
                    self.read_custom_menus(dlg);
                }
                Err(x) => dlg.error = Some(x),
            },
            Some(false) => dlg.edit = None,
            None => {}
        }
    }

    /// Writes the edit: key `02` = the base, the §2.6 bits (0x06 as an
    /// empty menu has it), the title calculation when overridden.
    fn apply_menu_edit(&mut self, e: &Edit) -> Result<(), String> {
        let d = self.doc.as_mut().ok_or("no file")?;
        let title = if e.override_title {
            Some(calc(crate::design::objects::compile(d, &e.title)?))
        } else {
            None
        };
        let mut bits = MODE_BITS
            .iter()
            .zip(e.modes)
            .filter(|(_, on)| *on)
            .fold(0, |a, (b, _)| a | b);
        if e.base == 0 {
            bits |= opt::STARTED_EMPTY;
        }
        if title.is_some() {
            bits |= opt::TITLE;
        }
        let new = mn::NewMenu {
            name: &e.name,
            comment: &e.comment,
            title,
            options: mn::encode_options(e.base, bits),
        };
        let (who, st) = (fmp12::save::AUTHOR, fmstore::update::Layout::default());
        let mut b = d.file.bytes().to_vec();
        mn::update_menu(&mut b, e.id, &new, who, st).map_err(|x| format!("{x:?}"))?;
        d.db.reload_schema(&mut d.file, b)
            .map_err(|x| x.to_string())?;
        self.menu_state.custom = None;
        self.dirty = true;
        Ok(())
    }
}

const STD: [mn::StandardBase; 2] = mn::STANDARD_BASES;

fn calc(source: Vec<u8>) -> fmstore::scripts::Calc {
    let exec = fmp12::calc::compiled(&source).unwrap_or_else(|_| source.clone());
    fmstore::scripts::Calc { source, exec }
}

fn fill_selected(ui: &egui::Ui, r: egui::Rect) {
    ui.painter().rect_filled(r, 0.0, rgb(0xDFF5FF));
    ui.painter()
        .rect_stroke(r, 0.0, Stroke::new(1.0, rgb(0x98DDFB)), Inside);
}

#[derive(Clone, Copy)]
enum Click {
    Ok,
    Edit,
}

/// The *Menus personnalisés* tab: the list, *Créer…*, *Modifier…*, OK.
fn list(ui: &mut egui::Ui, dlg: &mut Dialog) -> Option<Click> {
    let o = wpf::origin(ui);
    wpf::text(ui, o, 12.0, 10.0, t("Custom Menus"), INK);
    wpf::list_box(ui, at(o, [12.0, 30.0, 536.0, 220.0]), rgb(0xB7D9ED));
    for (x, title) in [(16.0, t("Menu Name")), (220.0, t("Display Title"))] {
        wpf::text(ui, o, x, 34.0, title, INK);
    }
    for (i, (id, name, title)) in dlg.menus.iter().enumerate() {
        let y = 54.0 + 20.0 * i as f32;
        let rr = at(o, [14.0, y, 532.0, 20.0]);
        if dlg.selected == Some(*id) {
            fill_selected(ui, rr);
        }
        let hits = [
            wpf::row(ui, rr, id),
            wpf::cell(
                ui,
                at(o, [16.0, y + 2.0, 200.0, 15.0]),
                200.0,
                name,
                ROW_INK,
            ),
            wpf::cell(
                ui,
                at(o, [220.0, y + 2.0, 320.0, 15.0]),
                320.0,
                title,
                ROW_INK,
            ),
        ];
        if hits.iter().any(|h| h.clicked()) {
            dlg.selected = Some(*id);
        }
    }
    if let Some(e) = &dlg.error {
        wpf::text(ui, o, 12.0, 260.0, e, rgb(0xC00000));
    }
    let b =
        |x: f32, s: &str, on: bool| wpf::button(ui, at(o, [x, 290.0, 90.0, 22.0]), s, on, false);
    if b(12.0, t("Create…"), true).clicked() {
        dlg.error = None;
        dlg.create = Some(Create {
            standard: true,
            pick: 0,
        });
    }
    let sel = dlg
        .selected
        .is_some_and(|s| dlg.menus.iter().any(|m| m.0 == s));
    if b(110.0, t("Edit…"), sel).clicked() {
        return Some(Click::Edit);
    }
    wpf::button(ui, at(o, [458.0, 290.0, 90.0, 22.0]), "OK", true, true)
        .clicked()
        .then_some(Click::Ok)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use super::*;
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable;

    fn dlg(h: &Harness<'_, App>) -> Dialog {
        h.ctx.data(|m| m.get_temp::<Dialog>(dialog_id())).unwrap()
    }

    fn click_last(h: &mut Harness<'_, App>, label: &str) {
        h.get_all_by_label(label).last().unwrap().click();
        h.run_steps(2);
    }

    /// v1.4 §2.5, CM10 through egui's input: *Créer…* starts from a
    /// standard menu by default; *Edition* gives « Edition Copie », its
    /// 16 items; *Ignorer le titre* offers `"&Edition"`; *Recherche* off
    /// and the title overridden give key `02` = `0000000300000029`.
    #[test]
    fn edition_copy_through_the_dialog() {
        let mut app = App::default();
        app.open("cm".into(), fmp12::schema_edit::new_file("cm").unwrap());
        let mut h = crate::ui_tests::harness_for(app);
        h.run_steps(2);
        let ctx = h.ctx.clone();
        h.state_mut().open_custom_menus(&ctx);
        h.run_steps(2);
        h.get_by_label(t("Create…")).click();
        h.run_steps(2);
        let c = dlg(&h).create.unwrap();
        assert!(c.standard, "« Commencer avec un menu standard » by default");
        let mut d = dlg(&h);
        d.create.as_mut().unwrap().pick = mn::CREATE_LIST
            .iter()
            .position(|n| *n == "Edition")
            .unwrap();
        h.ctx.data_mut(|m| m.insert_temp(dialog_id(), d));
        h.run_steps(2);
        click_last(&mut h, "OK");
        let e = dlg(&h).edit.expect("the editor opens on the new menu");
        assert_eq!(
            (
                e.name.as_str(),
                e.title.as_str(),
                e.override_title,
                e.items.len()
            ),
            ("Edition Copie", "\"&Edition\"", false, 16)
        );
        assert_eq!(e.items[4], "Copier    Ctrl+C");
        h.get_by_label(t("Override:")).click();
        h.run_steps(2);
        h.get_by_role_and_label(egui::accesskit::Role::CheckBox, t("Find"))
            .click();
        h.run_steps(2);
        click_last(&mut h, "OK");
        assert!(dlg(&h).edit.is_none(), "{:?}", dlg(&h).error);
        let d = h.state().doc.as_ref().unwrap();
        let m = mn::read_menus(d.file.bytes()).unwrap().remove(&25).unwrap();
        let hex: String = m
            .options
            .unwrap()
            .iter()
            .map(|b| format!("{b:02X}"))
            .collect();
        assert_eq!(hex, "0000000300000029", "CM10 02");
        assert_eq!(m.name, "Edition Copie", "CM10 10");
        assert_eq!(
            m.title.as_ref().and_then(mn::constant_value).as_deref(),
            Some("&Edition"),
            "CM10 01"
        );
        // SCH-08 v1.5 §2.8: byte 3 `70`, `30` for the two sub-menus, `40`
        // for *Réglages…*.
        let b3: Vec<u8> = m.items.iter().map(|i| i.bytes[3]).collect();
        assert_eq!(b3.len(), 16);
        assert_eq!((b3[10], b3[11], b3[15]), (0x30, 0x30, 0x40));
        assert!(b3[..10].iter().all(|&b| b == 0x70), "{b3:?}");
        assert_eq!(
            dlg(&h).menus,
            [(25, "Edition Copie".into(), "\"&Edition\"".into())]
        );
        assert!(h.state().dirty);
    }
}
