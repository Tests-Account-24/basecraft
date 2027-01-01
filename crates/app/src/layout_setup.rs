//! Layouts › Layout Setup… (FileMaker's « Format de modèle »): General,
//! Views, Printing and Script Triggers tabs, laid out and labelled like
//! FileMaker Pro 26's dialog. The settings are fields of
//! [`fmp12::layouts::Layout`] (`docs/FORMAT.md` §10, "Layout Setup"),
//! written by the layout writer. Browse mode applies the available views,
//! Quick Find and "Include in layout menus" ([`App::enforce_view`] and the
//! layout bar).

use eframe::egui;
use fmp12::layouts::{Layout, LayoutObject, setup};
use fmstore::labels::{F1_COLUMNS, F1_VERTICAL};
use fmstore::runtime::quickfind::{QF_EXCLUDED, RESET_PROMPT};
// `ev`, not `event`: coverage_tests counts `event::` uses as triggers
// the app fires; this module only lists them.
use fmp12::triggers::{Trigger, event as ev, mode};
use script::View;

use crate::{App, Doc, i18n, wpf};

pub fn t(key: &'static str) -> &'static str {
    if !i18n::french() {
        return key;
    }
    match key {
        "Layout Setup" => "Format de modèle",
        "General" => "Général",
        "Views" => "Vues",
        "Printing" => "Impression",
        "Script Triggers" => "Déclencheurs de script",
        "Layout Name" => "Nom",
        "Include in layout menus" => "Afficher dans les menus de modèle",
        "Show records from:" => "Afficher les enregistrements de :",
        "Save record changes automatically" => "Enregistrer autom. les modif. d'enreg.",
        "Show field frames when record is active" => "Afficher cadres de rubr. quand enreg. actif",
        "Delineate fields on current row only" => {
            "Délimiter les rubr. pour l'enreg. actuel uniquement"
        }
        "Show current record indicator in List view" => {
            "Afficher indicateur enreg. actif dans la vue Liste"
        }
        "Menu Set:" => "Jeu de menus :",
        "[Standard FileMaker Menus]" => "[Menus FileMaker standard]",
        "[File Default]" => "[Menus par défaut du fichier]",
        "Manage Custom Menus…" => "Gérer les menus personnalisés…",
        "Enable Quick Find" => "Activer la recherche rapide",
        "Reset Quick Find" => "Réinitialiser la recherche rapide",
        "Behavior" => "Comportement",
        "Include field for Quick Find" => "Inclure la rubrique dans la recherche rapide",
        "Yes" => "Oui",
        "No" => "Non",
        "Views available in Browse and Find mode:" => {
            "Vues disponibles en mode Utilisation et mode Recherche :"
        }
        "Form" => "Formulaire",
        "List" => "Liste",
        "Table" => "Tableau",
        "Properties…" => "Propriétés...",
        "(at least one view must be selected)" => "(une vue au moins doit être sélectionnée)",
        "Default view:" => "Vue par défaut :",
        "Form View" => "Vue Formulaire",
        "List View" => "Vue Liste",
        "Table View" => "Vue Tableau",
        "Print in" => "Imprimer sur",
        "columns" => "colonne(s)",
        "Across first" => "Sens horizontal",
        "Down first" => "Sens vertical",
        "Use fixed page margins" => "Utiliser des marges de page fixes",
        "Top:" => "Haut :",
        "Bottom:" => "Bas :",
        "Left:" => "Gauche :",
        "Right:" => "Droite :",
        "Inside:" => "Intérieure :",
        "Outside:" => "Extérieure :",
        "Facing pages" => "Recto verso",
        "Specify a script to run for an event" => {
            "Spécifier un script à exécuter pour un événement"
        }
        "Event" => "Evénement",
        "Script Trigger Properties" => "Propriétés de déclencheur de script",
        "Event:" => "Evénement :",
        "Script:" => "Script :",
        "Enable in:" => "Activer en :",
        "Browse" => "Utilisation",
        "Find" => "Recherche",
        "Preview" => "Prévisualisation",
        "OnRecordLoad" => "SurChargementEnregistrement",
        "OnRecordCommit" => "SurValidationEnregistrement",
        "OnRecordRevert" => "SurRetablirEnregistrement",
        "OnLayoutKeystroke" => "SurFrappeClavierModele",
        "OnLayoutEnter" => "SurEntreeModele",
        "OnLayoutExit" => "SurSortieModele",
        "OnLayoutSizeChange" => "SurModificationTailleModele",
        "OnModeEnter" => "SurEntreeMode",
        "OnModeExit" => "SurSortieMode",
        "OnViewChange" => "SurChangementVue",
        "OnGestureTap" => "SurGesteAppui",
        "OnExternalCommandReceived" => "SurRéceptionCommandeExterne",
        "OnObjectEnter" => "SurEntreeObjet",
        "OnObjectKeystroke" => "SurFrappeClavierObjet",
        "OnObjectModify" => "SurModificationObjet",
        "OnObjectValidate" => "SurValidationObjet",
        "OnObjectSave" => "SurEnregistrementObjet",
        "OnObjectExit" => "SurSortieObjet",
        "OnPanelSwitch" => "SurChangementPanneau",
        "OnObjectAVPlayerChange" => "SurChangementObjetAVPlayer",
        "Parameter:" => "Paramètre :",
        "Set Script Triggers" => "Définir les déclencheurs de script",
        "If the script returns True, the original event proceeds normally; otherwise the event is canceled." => {
            "Si le script renvoie la valeur True, l'événement d'origine se poursuit normalement ; sinon, l'événement est annulé."
        }
        k => i18n::tr(k),
    }
}

/// Layout events in the order of FileMaker's list.
const EVENTS: [u16; 12] = [
    ev::RECORD_LOAD,
    ev::RECORD_COMMIT,
    ev::RECORD_REVERT,
    ev::LAYOUT_KEYSTROKE,
    ev::LAYOUT_ENTER,
    ev::LAYOUT_EXIT,
    ev::LAYOUT_SIZE_CHANGE,
    ev::MODE_ENTER,
    ev::MODE_EXIT,
    ev::VIEW_CHANGE,
    ev::GESTURE_TAP,
    ev::EXTERNAL_COMMAND_RECEIVED,
];

/// Events FileMaker lets run in Preview mode (it greys the box out for
/// record events and keystrokes). ponytail: from the dialog of
/// OnRecordLoad only; the others follow FileMaker's documentation.
fn preview_allowed(e: u16) -> bool {
    !matches!(
        e,
        ev::RECORD_LOAD
            | ev::RECORD_COMMIT
            | ev::RECORD_REVERT
            | ev::LAYOUT_KEYSTROKE
            | ev::GESTURE_TAP
    )
}

#[derive(Clone, Copy, PartialEq)]
pub enum Tab {
    General,
    Views,
    Printing,
    Triggers,
}

/// The dialog's state: a copy of the layout being set up.
pub struct Setup {
    pub layout: Layout,
    pub tab: Tab,
    /// Event selected in the Script Triggers list.
    event: u16,
    /// Parameter calculations being typed, per event.
    params: std::collections::BTreeMap<u16, String>,
    /// The name box has had its first focus (VIS-25: name selected).
    focused: bool,
    /// SCH-08: the custom menu sets (id, name), read once by
    /// `fmstore::menus`.
    sets: Option<Vec<(u64, String)>>,
    /// Whether the account has Manage Custom Menus, and that the menu set
    /// list asked for it.
    pub can_manage: bool,
    pub manage_menus: bool,
    /// A parameter that is no calculation: what OK says of it.
    refused: Option<String>,
}

impl Setup {
    pub fn new(l: &Layout) -> Self {
        Setup {
            layout: Layout {
                options: l.usual_options(),
                ..l.clone()
            },
            tab: Tab::General,
            event: EVENTS[0],
            params: Default::default(),
            focused: false,
            sets: None,
            can_manage: false,
            manage_menus: false,
            refused: None,
        }
    }

    /// Draws the dialog: `Some(true)` OK, `Some(false)` Cancel.
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        doc: &Doc,
        scripts: &[(u32, String)],
    ) -> Option<bool> {
        let mut out = None;
        // VIS-25: FileMaker's WPF dialog, 434 × 388 px; the tab control
        // 10 px in, OK and Annuler under it.
        let ok = !self.layout.name.trim().is_empty() && self.layout.views().contains(&true);
        let shut = wpf::dialog(
            ctx,
            "layout_setup",
            t("Layout Setup"),
            [434.0, 388.0],
            |ui| {
                let o = wpf::origin(ui);
                let page = wpf::at(o, [11.0, 61.0, 414.0, 311.0]);
                let tabs = [Tab::General, Tab::Views, Tab::Printing, Tab::Triggers];
                let names = ["General", "Views", "Printing", "Script Triggers"].map(t);
                let sel = tabs.iter().position(|x| *x == self.tab).unwrap_or(0);
                wpf::tab_captions(ui, o, 13.0, 41.0, &names, sel);
                if let Some(i) = wpf::tabs(ui, o, 13.0, 41.0, &names, sel, page) {
                    self.tab = tabs[i];
                }
                if self.tab == Tab::General {
                    self.general(ui, o, doc);
                } else {
                    // ponytail: the other tabs keep egui's own layout in the
                    // page; VIS-25 measures Général only.
                    let mut child =
                        ui.new_child(egui::UiBuilder::new().max_rect(page.shrink(10.0)));
                    egui::ScrollArea::vertical()
                        .id_salt("setup_page")
                        .show(&mut child, |ui| match self.tab {
                            Tab::Views => self.views(ui),
                            Tab::Printing => self.printing(ui),
                            _ => self.triggers(ui, doc, scripts),
                        });
                }
                let b = |x: f32| wpf::at(o, [x, 387.0, 75.0, 22.0]);
                if wpf::button(ui, b(270.0), "OK", ok, true).clicked() {
                    self.layout.name = self.layout.name.trim().to_string();
                    match refused_param(doc, &self.layout.triggers, &self.params) {
                        None => out = Some(true),
                        Some((e, why)) => {
                            (self.tab, self.event) = (Tab::Triggers, e);
                            self.refused = Some(why);
                        }
                    }
                }
                if wpf::button(ui, b(350.0), t("Cancel"), true, false).clicked() {
                    out = Some(false);
                }
                if let Some(e) = &self.refused
                    && crate::design::ok_alert(ui.ctx(), "setup_refused", e)
                {
                    self.refused = None;
                }
            },
        );
        if shut {
            out = Some(false);
        }
        out
    }

    /// VIS-25's Général tab at the sheet's rectangles.
    fn general(&mut self, ui: &mut egui::Ui, o: egui::Pos2, doc: &Doc) {
        use wpf::{INK, at};
        let l = &mut self.layout;
        wpf::text(ui, o, 36.0, 76.0, t("Layout Name"), INK);
        // Opens with the name selected and the focus in its box.
        let r = wpf::text_box(
            ui,
            at(o, [35.0, 95.0, 370.0, 22.0]),
            &mut l.name,
            t("Layout Name"),
            true,
        );
        if !self.focused {
            self.focused = true;
            r.request_focus();
            let mut st = egui::TextEdit::load_state(ui.ctx(), r.id).unwrap_or_default();
            let all = egui::text::CCursorRange::two(
                egui::text::CCursor::new(0),
                egui::text::CCursor::new(l.name.chars().count()),
            );
            st.cursor.set_char_range(Some(all));
            st.store(ui.ctx(), r.id);
        }
        let check =
            |ui: &egui::Ui, y: f32, v: &mut u64, bit: u64, inverted: bool, label: &'static str| {
                let mut on = (*v & bit != 0) != inverted;
                if wpf::check(ui, o, 35.0, y, t(label), &mut on, true).clicked() {
                    set(v, bit, on != inverted);
                }
            };
        check(
            ui,
            123.0,
            &mut l.flags,
            setup::HIDDEN,
            true,
            "Include in layout menus",
        );
        wpf::text(ui, o, 35.0, 161.0, t("Show records from:"), INK);
        let cur = (l.table_occurrence & 0xFFF) as u32;
        let name = doc.db.occurrences.iter().find(|o| o.id == cur);
        let items: Vec<(u32, &str, bool)> = doc
            .db
            .occurrences
            .iter()
            .map(|o| (o.id, o.name.as_str(), o.id == cur))
            .collect();
        let r = at(o, [215.0, 157.0, 190.0, 21.0]);
        let shown = name.map_or("?", |o| o.name.as_str());
        if let Some(id) = wpf::combo_look(ui, r, "setup_to", shown, true, &items, true) {
            l.table_occurrence = 0x104000 | u64::from(id);
        }
        for (y, bit, inverted, label) in [
            (
                183.0,
                setup::NO_AUTO_SAVE,
                true,
                "Save record changes automatically",
            ),
            (
                206.0,
                setup::FIELD_FRAMES,
                false,
                "Show field frames when record is active",
            ),
            (
                229.0,
                setup::DELINEATE,
                false,
                "Delineate fields on current row only",
            ),
            (
                251.0,
                setup::NO_RECORD_INDICATOR,
                true,
                "Show current record indicator in List view",
            ),
        ] {
            check(ui, y, &mut l.options, bit, inverted, label);
        }
        wpf::text(ui, o, 35.0, 278.0, t("Menu Set:"), INK);
        // SCH-08 §2.1: the standard set, the file's custom sets (read by
        // `fmstore::menus`), then the file default.
        let sets = self.sets.get_or_insert_with(|| {
            let sets = fmstore::menus::read_menu_sets(doc.file.bytes()).unwrap_or_default();
            sets.into_values()
                .filter(|s| !s.standard)
                .map(|s| (u64::from(s.id), s.name))
                .collect()
        });
        let set_name = |id: u64| match id {
            0 => t("[File Default]").to_string(),
            1 => t("[Standard FileMaker Menus]").to_string(),
            n => sets
                .iter()
                .find(|s| s.0 == n)
                // SCH-08 v1.6 §2.9: a deleted set's id stays, shown so.
                .map_or_else(|| i18n::shown("<inconnu>"), |s| s.1.clone()),
        };
        let ids = std::iter::once(1)
            .chain(sets.iter().map(|s| s.0))
            .chain([0])
            .chain(
                (l.menu_set > 1 && !sets.iter().any(|s| s.0 == l.menu_set)).then_some(l.menu_set),
            );
        let names: Vec<(u64, String)> = ids.map(|i| (i, set_name(i))).collect();
        let r = at(o, [126.0, 274.0, 279.0, 21.0]);
        let cur = set_name(l.menu_set);
        wpf::combo_menu(ui, r, "setup_menu_set", &cur, true, false, |ui| {
            for (id, name) in &names {
                if ui.selectable_label(*id == l.menu_set, name).clicked() {
                    l.menu_set = *id;
                }
            }
            ui.separator();
            let b = egui::Button::selectable(false, t("Manage Custom Menus…"));
            self.manage_menus = ui.add_enabled(self.can_manage, b).clicked();
        });
        if self.manage_menus {
            self.sets = None;
        }
        check(
            ui,
            324.0,
            &mut l.options,
            setup::NO_QUICK_FIND,
            true,
            "Enable Quick Find",
        );
        let on = l.objects.iter().any(|o| !in_quick_find(o));
        let r = at(o, [210.0, 318.0, 195.0, 22.0]);
        if wpf::button(ui, r, t("Reset Quick Find"), on, false).clicked() {
            ask_reset(ui);
        }
        if reset_answer(ui) {
            reset_quick_find(&mut l.objects);
        }
    }

    fn views(&mut self, ui: &mut egui::Ui) {
        let l = &mut self.layout;
        let before = l.options;
        ui.label(t("Views available in Browse and Find mode:"));
        for (bit, name) in [
            (setup::NO_FORM, "Form"),
            (setup::NO_LIST, "List"),
            (setup::NO_TABLE, "Table"),
        ] {
            ui.horizontal(|ui| {
                ui.add_space(40.0);
                flag(ui, &mut l.options, bit, true, name);
                if bit == setup::NO_TABLE {
                    // ponytail: Table View Properties (grid, parts, column
                    // headers, row height) are not decoded.
                    ui.add_enabled(false, egui::Button::new(t("Properties…")));
                }
            });
        }
        ui.label(t("(at least one view must be selected)"));
        let views = l.views();
        // The default view stays one of the available views, once they change.
        if l.options != before
            && !views[l.default_view()]
            && let Some(v) = views.iter().position(|v| *v)
        {
            l.set_default_view(v);
        }
        let names = ["Form View", "List View", "Table View"];
        ui.horizontal(|ui| {
            ui.label(t("Default view:"));
            egui::ComboBox::from_id_salt("setup_default_view")
                .selected_text(t(names[l.default_view()]))
                .show_ui(ui, |ui| {
                    for (v, name) in names.iter().enumerate() {
                        let r = ui.add_enabled(
                            views[v],
                            egui::Button::selectable(l.default_view() == v, t(name)),
                        );
                        if r.clicked() {
                            l.set_default_view(v);
                        }
                    }
                });
        });
    }

    /// LAY-11 §2.4.1: the check boxes and the direction are `F1` bits
    /// ([`fmstore::labels::PrintFlags`]), written by [`write_print_setups`].
    fn printing(&mut self, ui: &mut egui::Ui) {
        let l = &mut self.layout;
        ui.horizontal(|ui| {
            flag(ui, &mut l.options, F1_COLUMNS, false, "Print in");
            let on = l.options & F1_COLUMNS != 0;
            ui.add_enabled(
                on,
                egui::DragValue::new(&mut l.columns)
                    .range(1..=99)
                    .clamp_existing_to_range(false),
            );
            ui.label(t("columns"));
        });
        let on = l.options & F1_COLUMNS != 0;
        ui.add_enabled_ui(on, |ui| {
            ui.horizontal(|ui| {
                ui.add_space(40.0);
                let mut down = l.options & F1_VERTICAL != 0;
                ui.radio_value(&mut down, false, t("Across first"));
                ui.radio_value(&mut down, true, t("Down first"));
                set(&mut l.options, F1_VERTICAL, down);
            });
        });
        ui.add_space(8.0);
        flag(
            ui,
            &mut l.options,
            setup::FIXED_MARGINS,
            false,
            "Use fixed page margins",
        );
        let fixed = l.options & setup::FIXED_MARGINS != 0;
        let facing = l.options & setup::FACING_PAGES != 0;
        ui.add_enabled_ui(fixed, |ui| {
            let (left, right) = if facing {
                ("Inside:", "Outside:")
            } else {
                ("Left:", "Right:")
            };
            egui::Grid::new("setup_margins").show(ui, |ui| {
                // Field 12 order: top, left, bottom, right.
                for row in [[("Top:", 0), (left, 1)], [("Bottom:", 2), (right, 3)]] {
                    for (name, i) in row {
                        ui.label(t(name));
                        ui.add(
                            egui::DragValue::new(&mut l.margins[i])
                                .range(0.0..=1000.0)
                                .clamp_existing_to_range(false)
                                .suffix(" pt"),
                        );
                    }
                    ui.end_row();
                }
            });
            flag(
                ui,
                &mut l.options,
                setup::FACING_PAGES,
                false,
                "Facing pages",
            );
        });
    }

    fn triggers(&mut self, ui: &mut egui::Ui, doc: &Doc, scripts: &[(u32, String)]) {
        let ts = &mut self.layout.triggers;
        let (event, params) = (&mut self.event, &mut self.params);
        triggers_editor(ui, doc, scripts, ts, &EVENTS, event, params, "setup");
    }
}

/// The Script Triggers list and its properties (SCR-04 §2.1): per event
/// a script, the modes it runs in and an optional parameter calculation,
/// edited in `ts`. Layout Setup's tab (layout events) and Format › Set
/// Script Triggers… (an object's events) share it; `event` is the event
/// selected, `params` the parameter texts being typed, `salt` keeps the
/// widget ids apart.
#[allow(clippy::too_many_arguments)]
pub fn triggers_editor(
    ui: &mut egui::Ui,
    doc: &Doc,
    scripts: &[(u32, String)],
    ts: &mut Vec<Trigger>,
    events: &[u16],
    event: &mut u16,
    params: &mut std::collections::BTreeMap<u16, String>,
    salt: &str,
) {
    let script_name = |id: u32| {
        scripts
            .iter()
            .find(|s| s.0 == id)
            .map_or(format!("#{id}"), |s| format!("“{}”", s.1))
    };
    ui.label(t("Specify a script to run for an event"));
    egui::ScrollArea::vertical()
        .max_height(150.0)
        .show(ui, |ui| {
            egui::Grid::new((salt, "triggers"))
                .striped(true)
                .show(ui, |ui| {
                    ui.strong(t("Event"));
                    ui.strong("Script");
                    ui.end_row();
                    for &e in events {
                        let name = fmp12::triggers::event_name(e).unwrap_or("?");
                        let i = ts.iter().position(|x| x.event == e);
                        ui.horizontal(|ui| {
                            let mut on = i.is_some();
                            if ui.checkbox(&mut on, "").changed() {
                                match (on, i) {
                                    (true, None) => ts.push(Trigger {
                                        event: e,
                                        script: scripts.first().map_or(0, |s| s.0),
                                        // SCR-04 §2.1: browse only, or all
                                        // three for the mode changes.
                                        modes: fmstore::triggers::Trigger::new(e, 0, None)
                                            .modes
                                            .into(),
                                        parameter: None,
                                    }),
                                    (false, Some(i)) => {
                                        ts.remove(i);
                                        params.remove(&e);
                                    }
                                    _ => {}
                                }
                                *event = e;
                            }
                            if ui.selectable_label(*event == e, t(name)).clicked() {
                                *event = e;
                            }
                        });
                        ui.label(
                            ts.iter()
                                .find(|x| x.event == e)
                                .map_or(String::new(), |x| script_name(x.script)),
                        );
                        ui.end_row();
                    }
                });
        });
    ui.separator();
    ui.strong(t("Script Trigger Properties"));
    let e = *event;
    ui.label(format!(
        "{} {}",
        t("Event:"),
        t(fmp12::triggers::event_name(e).unwrap_or("?"))
    ));
    let Some(tr) = ts.iter_mut().find(|x| x.event == e) else {
        return;
    };
    ui.horizontal(|ui| {
        ui.label(t("Script:"));
        egui::ComboBox::from_id_salt((salt, "trigger_script"))
            .selected_text(script_name(tr.script))
            .show_ui(ui, |ui| {
                for (id, name) in scripts {
                    ui.selectable_value(&mut tr.script, *id, name);
                }
            });
    });
    ui.horizontal(|ui| {
        ui.label(t("Enable in:"));
        for (bit, name) in [(mode::BROWSE, "Browse"), (mode::FIND, "Find")] {
            let mut on = tr.modes & bit != 0;
            ui.checkbox(&mut on, t(name));
            set32(&mut tr.modes, bit, on);
        }
        ui.add_enabled_ui(preview_allowed(e), |ui| {
            let mut on = tr.modes & mode::PREVIEW != 0;
            ui.checkbox(&mut on, t("Preview"));
            set32(&mut tr.modes, mode::PREVIEW, on);
        });
    });
    // The optional script parameter (a calculation), compiled as typed.
    ui.label(t("Parameter:"));
    let buf = params.entry(e).or_insert_with(|| {
        tr.parameter
            .as_ref()
            .map(|p| crate::design::objects::calc_text(doc, &p.0))
            .unwrap_or_default()
    });
    let resp = ui.add(
        egui::TextEdit::singleline(buf)
            .id_salt((salt, "trigger_param", e))
            .desired_width(f32::INFINITY),
    );
    let result = if buf.trim().is_empty() {
        Ok(None)
    } else {
        crate::design::objects::compile(doc, buf).map(Some)
    };
    match result {
        Err(err) => {
            ui.colored_label(egui::Color32::from_rgb(190, 40, 40), err);
        }
        Ok(p) if resp.changed() => tr.parameter = p.map(fmp12::scripts::Calc),
        Ok(_) => {}
    }
}

/// The first event of `ts` whose parameter typed in `params` is no
/// calculation (its text would be lost), and why.
pub fn refused_param(
    doc: &Doc,
    ts: &[Trigger],
    params: &std::collections::BTreeMap<u16, String>,
) -> Option<(u16, String)> {
    use crate::design::objects::{calc_text, compile};
    ts.iter().find_map(|x| {
        let typed = params.get(&x.event).filter(|s| !s.trim().is_empty())?;
        let stored = x.parameter.as_ref().map(|p| calc_text(doc, &p.0));
        // (One shown as it is stored stays as it is.)
        if stored.as_ref() == Some(typed) {
            return None;
        }
        compile(doc, typed).err().map(|e| (x.event, e))
    })
}

fn set(v: &mut u64, bit: u64, on: bool) {
    if on {
        *v |= bit;
    } else {
        *v &= !bit;
    }
}

fn set32(v: &mut u32, bit: u32, on: bool) {
    if on {
        *v |= bit;
    } else {
        *v &= !bit;
    }
}

/// A checkbox for one bit; `inverted` when the bit means "off".
fn flag(ui: &mut egui::Ui, v: &mut u64, bit: u64, inverted: bool, label: &'static str) {
    let mut on = (*v & bit != 0) != inverted;
    if ui.checkbox(&mut on, t(label)).changed() {
        set(v, bit, on != inverted);
    }
}

/// The Printing tab's settings of a layout.
fn print_setup(l: &Layout) -> (u64, u64, [f64; 4]) {
    use fmstore::labels::{F1_DUPLEX, F1_FIXED_MARGINS};
    let bits = F1_COLUMNS | F1_VERTICAL | F1_FIXED_MARGINS | F1_DUPLEX;
    (l.options & bits, l.columns, l.margins)
}

/// LAY-11 §2.4.1: the Printing tab's *OK* through
/// [`fmstore::labels::set_print_setup`], into `bytes` (the layouts just
/// written over `old`) for each layout whose settings differ from
/// `old`'s: the `F1` bits, the columns, the margins and the column width.
// ponytail: a refused write keeps the layout writer's bytes (same bits,
// field 10 not recomputed).
pub fn write_print_setups(bytes: Vec<u8>, old: &fmp12::File, d: &Doc) -> Vec<u8> {
    use fmstore::labels::{Margins, PrintFlags, set_print_setup};
    let before = fmp12::layouts::layouts(old).unwrap_or_default();
    let (user, account) = crate::author_names(d);
    let who = fmstore::tables::Author {
        user: &user,
        account: &account,
    };
    let mut b = bytes.clone();
    for l in &d.db.layouts {
        let was = before.iter().find(|o| o.id == l.id);
        if was.is_none_or(|o| print_setup(o) == print_setup(l)) {
            continue;
        }
        let [top, left, bottom, right] = l.margins;
        let m = Margins {
            top,
            left,
            bottom,
            right,
        };
        let flags = PrintFlags::decode(l.options);
        let n = u32::try_from(l.columns).unwrap_or(1);
        let st = fmstore::update::Layout::default();
        if set_print_setup(&mut b, l.id, flags, n, m, who, st).is_err() {
            return bytes;
        }
    }
    b
}

/// Copies the Layout Setup settings of `from` into `to`; true if any changed.
pub fn apply(to: &mut Layout, from: &Layout) -> bool {
    let same = to.name == from.name
        && to.table_occurrence == from.table_occurrence
        && to.usual_options() == from.usual_options()
        && to.flags == from.flags
        && to.menu_set == from.menu_set
        && to.columns == from.columns
        && to.margins == from.margins
        && to.triggers == from.triggers;
    if !same {
        to.name.clone_from(&from.name);
        to.table_occurrence = from.table_occurrence;
        if to.usual_options() != from.usual_options() {
            to.options = from.options;
        }
        to.flags = from.flags;
        to.menu_set = from.menu_set;
        if to.columns != from.columns {
            // 🔸 Computed again for another number of columns, which the old
            // width could put past the page.
            to.column_width = 0.0;
        }
        to.columns = from.columns;
        to.margins = from.margins;
        to.triggers.clone_from(&from.triggers);
    }
    // « Réinitialiser la recherche rapide » in the dialog.
    let mut reset = false;
    for (o, f) in to.objects.iter_mut().zip(&from.objects) {
        if o.id == f.id && (o.field_flags, o.options) != (f.field_flags, f.options) {
            (o.field_flags, o.options) = (f.field_flags, f.options);
            reset = true;
        }
    }
    !same || reset
}

/// FND-07: field object `o` is searched by Quick Find.
pub fn in_quick_find(o: &LayoutObject) -> bool {
    o.field_flags & QF_EXCLUDED == 0
}

/// Inspector › Data › Behavior « Inclure la rubrique dans la recherche
/// rapide », stored as `fmstore::runtime::quickfind` does: field 8.1 bit
/// `8000` (from its default 32); the object flags are kept (LAY-06 v1.7:
/// their `00400000` marks the objects selected at saving).
pub fn set_quick_find(o: &mut LayoutObject, include: bool) {
    if include {
        o.field_flags &= !QF_EXCLUDED;
    } else {
        if o.field_flags == 0 {
            o.field_flags = 32;
        }
        o.field_flags |= QF_EXCLUDED;
    }
}

/// *Réinitialiser la recherche rapide*, answered *Oui*: every excluded
/// field object is included again, except the locked ones.
pub fn reset_quick_find(objects: &mut [LayoutObject]) {
    for o in objects
        .iter_mut()
        .filter(|o| !in_quick_find(o) && o.options & fmp12::layouts::LOCKED == 0)
    {
        set_quick_find(o, true);
    }
}

/// The *Réinitialiser la recherche rapide* button, enabled when a field
/// object of `objects` is excluded, then FileMaker's question
/// ([`RESET_PROMPT`], *Oui* / *Non*). `true` once answered *Oui*.
pub fn reset_quick_find_button(ui: &mut egui::Ui, objects: &[LayoutObject]) -> bool {
    let on = objects.iter().any(|o| !in_quick_find(o));
    if ui
        .add_enabled(on, egui::Button::new(t("Reset Quick Find")))
        .clicked()
    {
        ask_reset(ui);
    }
    reset_answer(ui)
}

const RESET_ID: &str = "bc_reset_quick_find";

/// Asks FileMaker's question of [`reset_quick_find_button`].
fn ask_reset(ui: &egui::Ui) {
    ui.data_mut(|d| d.insert_temp(egui::Id::NULL.with(RESET_ID), true));
}

/// The question asked by [`ask_reset`], while it is: `true` once
/// answered *Oui*.
fn reset_answer(ui: &egui::Ui) -> bool {
    let id = egui::Id::NULL.with(RESET_ID);
    if !ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(false) {
        return false;
    }
    let prompt = if i18n::french() {
        RESET_PROMPT
    } else {
        "Reset the Quick Find setting of all fields on this layout to the default? (Locked fields cannot be reset.)"
    };
    let mut answer = None;
    egui::Modal::new(id.with("ask")).show(ui.ctx(), |ui| {
        ui.label(prompt);
        ui.horizontal(|ui| {
            if ui.button(t("Yes")).clicked() {
                answer = Some(true);
            }
            if ui.button(t("No")).clicked() {
                answer = Some(false);
            }
        });
    });
    match answer {
        Some(a) => {
            ui.data_mut(|d| d.remove::<bool>(id));
            a
        }
        None => false,
    }
}

/// Browse mode's Layout Setup effects on the fields of record `rec`:
/// (frames, plain). Frames around them when it is the `active` record
/// ("Show field frames when record is active"); no fill or border on a
/// list row other than the `current` one ("Delineate fields on current
/// row only").
pub fn field_marks(
    options: u64,
    list: bool,
    rec: Option<usize>,
    active: Option<usize>,
    current: Option<usize>,
) -> (bool, bool) {
    let frames = options & setup::FIELD_FRAMES != 0 && rec.is_some() && rec == active;
    let plain = list && options & setup::DELINEATE != 0 && rec != current;
    (frames, plain)
}

/// "Show current record indicator in List view" (on by default).
pub fn record_indicator(l: &Layout) -> bool {
    l.options & setup::NO_RECORD_INDICATOR == 0
}

/// The view each window last showed each layout in.
#[derive(Default)]
pub struct Views {
    /// (window, layout id) → view.
    shown: std::collections::BTreeMap<(String, u32), View>,
    /// The window and layout of the last frame, and its view.
    last: Option<((String, u32), View)>,
    /// A view a script set there (LAY-07 §2.3: one the layout does not
    /// offer too), kept while the layout offers the same ones.
    set: Option<((String, u32), View, [bool; 3])>,
}

impl App {
    /// Views the current layout offers in Browse and Find mode.
    pub fn views_allowed(&self) -> [bool; 3] {
        self.doc
            .as_ref()
            .and_then(|d| d.layouts.get(self.layout))
            .map_or([true; 3], Layout::views)
    }

    /// The current layout's "Enable Quick Find".
    pub fn quick_find_enabled(&self) -> bool {
        self.doc
            .as_ref()
            .and_then(|d| d.layouts.get(self.layout))
            .is_none_or(|l| l.options & setup::NO_QUICK_FIND == 0)
    }

    /// FileMaker opens a layout in its default view the first time a
    /// window shows it, then in the view it was left in (a script that
    /// changes the layout and the view at once keeps its view). A view the
    /// layout does not offer becomes its default view.
    pub fn enforce_view(&mut self) {
        let key = (
            self.front_name(),
            self.doc
                .as_ref()
                .and_then(|d| d.layouts.get(self.layout))
                .map_or(0, |l| l.id),
        );
        let first = self
            .layout_views
            .last
            .as_ref()
            .is_none_or(|(k, v)| *k != key && *v == self.view);
        if first {
            let d = self
                .doc
                .as_ref()
                .and_then(|d| d.layouts.get(self.layout))
                .map_or(0, Layout::default_view);
            self.view = self
                .layout_views
                .shown
                .get(&key)
                .copied()
                .unwrap_or([View::Form, View::List, View::Table][d]);
        }
        let now = (key.clone(), self.view, self.views_allowed());
        let last = self.layout_views.last.as_ref();
        if first {
            self.layout_views.set = None;
        }
        if !first && last.is_some_and(|(_, v)| *v != self.view) {
            self.layout_views.set = Some(now);
        } else if self.layout_views.set.as_ref() != Some(&now) {
            self.allowed_view();
        }
        self.layout_views.shown.insert(key.clone(), self.view);
        self.layout_views.last = Some((key, self.view));
    }

    fn allowed_view(&mut self) {
        let views = self.views_allowed();
        let i = match self.view {
            View::Form => 0,
            View::List => 1,
            View::Table => 2,
        };
        if views[i] {
            return;
        }
        let d = self
            .doc
            .as_ref()
            .and_then(|d| d.layouts.get(self.layout))
            .map_or(0, Layout::default_view);
        let d = if views[d] {
            d
        } else {
            views.iter().position(|v| *v).unwrap_or(0)
        };
        self.view = [View::Form, View::List, View::Table][d];
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use egui_kittest::kittest::Queryable;

    use super::*;
    use crate::ui_tests::{harness_for, shot};

    /// Layouts › Layout Setup… in Layout mode: the four tabs, Quick Find
    /// and fixed margins changed, OK, Exit Layout › Save; the settings
    /// reach the file, and Browse mode greys out Quick Find. Screenshots
    /// `setup_*` with `BASECRAFT_SHOTS`.
    #[test]
    fn layout_setup_dialog() {
        let Some(mut app) = crate::tests::template("Contacts") else {
            return;
        };
        app.doc.as_mut().unwrap().path = None;
        let mut h = harness_for(app);
        h.run_steps(4);
        let d = h.state().doc.as_ref().unwrap();
        let i = d
            .layouts
            .iter()
            .position(|l| l.name == "Contact Details")
            .unwrap();
        h.state_mut().layout = i;
        h.run_steps(2);
        assert!(h.state().quick_find_enabled());
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::L);
        h.run_steps(3);
        // Layouts › Layout Setup… (APP-01: no such button in the layout bar).
        h.get_by_label(i18n::tr("Layouts")).click();
        h.run_steps(2);
        h.get_by_label(i18n::tr("Layout Setup…")).click();
        h.run_steps(3);
        shot(&mut h, "setup_general");
        h.get_by_label(t("Include in layout menus"));
        h.get_by_label(t("Enable Quick Find")).click();
        h.run_steps(2);
        for tab in ["Views", "Script Triggers", "Printing"] {
            // (Its caption is labelled too, as WPF exposes it.)
            h.get_by_role_and_label(egui::accesskit::Role::Tab, t(tab))
                .click();
            h.run_steps(2);
            shot(&mut h, &format!("setup_{tab}"));
        }
        h.get_by_label(t("Use fixed page margins")).click();
        h.run_steps(2);
        h.get_by_label("OK").click();
        h.run_steps(3);
        let ds = h.state().designer.as_ref().unwrap();
        let want = setup::NO_QUICK_FIND | setup::FIXED_MARGINS;
        assert_eq!(ds.layout.options & want, want);
        h.get_by_label(i18n::tr("Exit Layout")).click();
        h.run_steps(6);
        h.get_by_label(i18n::tr("Save")).click();
        h.run_steps(3);
        assert!(!h.state().quick_find_enabled());
        let d = h.state().doc.as_ref().unwrap();
        let bytes = fmp12::save::save_layouts(&d.file, &d.db.layouts).unwrap();
        let back = fmp12::layouts::layouts(&fmp12::File::from_bytes(bytes).unwrap()).unwrap();
        let l = back.iter().find(|l| l.name == "Contact Details").unwrap();
        assert_eq!(l.options & want, want);
    }

    /// A layout made by BaseCraft stores no options: the dialog shows the
    /// usual ones, OK without a change stores nothing, and the first one
    /// changed is stored with them.
    #[test]
    fn first_option_is_stored_with_the_usual_ones() {
        let mut app = crate::ui_tests::shop_app();
        let i = app.layout;
        let d = app.doc.as_mut().unwrap();
        assert_eq!(d.layouts[i].options, 0);
        let id = d.layouts[i].id;
        app.enter_layout();
        let mut h = crate::ui_tests::harness_for(app);
        let now = |h: &egui_kittest::Harness<'_, App>| {
            h.state().designer.as_ref().unwrap().layout.options
        };
        for change in [false, true] {
            h.state_mut().designer.as_mut().unwrap().open_setup();
            h.run_steps(3);
            let on = h.get_by_label(t("Delineate fields on current row only"));
            let on = egui_kittest::kittest::NodeT::accesskit_node(&on).toggled();
            assert_eq!(on, Some(egui::accesskit::Toggled::True));
            if change {
                h.get_by_label(t("Show field frames when record is active"))
                    .click();
                h.run_steps(2);
            }
            h.get_by_label("OK").click();
            h.run_steps(3);
            let want = if change {
                setup::USUAL | setup::FIELD_FRAMES
            } else {
                0
            };
            assert_eq!(now(&h), want);
            assert_eq!(h.state().designer.as_ref().unwrap().changed(), change);
        }
        // A layout of the file alike, written by fmstore's own writer.
        let d = h.state().doc.as_ref().unwrap();
        let mut b = d.file.bytes().to_vec();
        let (who, st) = (fmp12::save::AUTHOR, fmstore::update::Layout::default());
        fmstore::runtime::quickfind::set_quick_find(&mut b, id, false, who, st).unwrap();
        let back = fmstore::layouts::read_layouts(&b).unwrap();
        assert_eq!(back[&id].f1, setup::USUAL | setup::NO_QUICK_FIND);
        // Report's default view.
        let mut l = Layout::default();
        l.set_default_view(1);
        assert_eq!(l.options, setup::USUAL | 0x200);
    }

    /// LAY-11 §2.4.1: without margins stored, the dialog starts from the
    /// print setup's 12 points; those the file holds stay, 36 too.
    #[test]
    fn fixed_margins_start_at_the_print_setups() {
        use fmstore::labels::{Margins, PrintFlags, read_print_setup, set_print_setup};
        for held in [None, Some(36.0)] {
            let mut app = crate::ui_tests::shop_app();
            let i = app.layout;
            let id = app.doc.as_ref().unwrap().layouts[i].id;
            if let Some(m) = held {
                let d = app.doc.as_mut().unwrap();
                let mut b = d.file.bytes().to_vec();
                let (who, st) = (fmp12::save::AUTHOR, fmstore::update::Layout::default());
                let none = PrintFlags::decode(0);
                set_print_setup(&mut b, id, none, 1, Margins::all(m), who, st).unwrap();
                d.db.reload_schema(&mut d.file, b).unwrap();
                crate::design::reload_layouts(d);
            }
            app.enter_layout();
            let mut h = harness_for(app);
            h.state_mut().designer.as_mut().unwrap().open_setup();
            h.run_steps(3);
            h.get_by_role_and_label(egui::accesskit::Role::Tab, t("Printing"))
                .click();
            h.run_steps(2);
            h.get_by_label(t("Use fixed page margins")).click();
            h.run_steps(2);
            h.get_by_label("OK").click();
            h.run_steps(3);
            let app = h.state_mut();
            let d = app.doc.as_mut().unwrap();
            app.designer.as_mut().unwrap().apply(d);
            crate::design::write_layouts(d).unwrap();
            let p = read_print_setup(d.file.bytes(), id).unwrap().unwrap();
            assert_eq!(p.margins, Margins::all(held.unwrap_or(12.0)));
        }
    }

    /// Script Triggers: the selected trigger's parameter box compiles what
    /// is typed into the trigger's parameter (written by the layout writer).
    #[test]
    fn trigger_parameter_box() {
        let Some(d) = crate::design::tests::template("Contacts") else {
            return;
        };
        let mut s = Setup::new(&d.layouts[0]);
        s.tab = Tab::Triggers;
        s.event = ev::LAYOUT_ENTER;
        s.layout.triggers = vec![Trigger {
            event: ev::LAYOUT_ENTER,
            script: 1,
            modes: mode::BROWSE,
            parameter: None,
        }];
        let mut h = egui_kittest::Harness::builder()
            .with_size([600.0, 700.0])
            .with_accessibility_check(false)
            .build_ui_state(
                |ui, st: &mut (Setup, Doc)| {
                    st.0.show(ui.ctx(), &st.1, &[(1, "Hello".into())]);
                },
                (s, d),
            );
        h.run_steps(2);
        h.get_by_role(egui::accesskit::Role::TextInput).click();
        h.run_steps(1);
        h.get_by_role(egui::accesskit::Role::TextInput)
            .type_text("\"hi\" & 1");
        h.run_steps(2);
        let st = h.state();
        let p = st.0.layout.triggers[0].parameter.as_ref().unwrap();
        assert_eq!(crate::design::objects::calc_text(&st.1, &p.0), "\"hi\" & 1");
    }

    #[test]
    fn views_follow_the_layout() {
        let Some(mut app) = crate::tests::template("Contacts") else {
            return;
        };
        let i = app.layout;
        let d = app.doc.as_mut().unwrap();
        d.layouts[i].options |= setup::NO_FORM | setup::NO_LIST;
        d.layouts[i].options &= !setup::NO_TABLE;
        app.view = View::Form;
        app.enforce_view();
        assert_eq!(app.view, View::Table);
        assert_eq!(app.views_allowed(), [false, false, true]);
    }

    #[test]
    fn apply_copies_settings() {
        let mut a = Layout::default();
        let mut b = a.clone();
        assert!(!apply(&mut a, &b));
        b.menu_set = 1;
        b.margins = [1.0, 2.0, 3.0, 4.0];
        assert!(apply(&mut a, &b));
        assert_eq!(a, b);
        // Another number of columns shares the page again.
        a.column_width = 189.0;
        assert!(!apply(&mut a, &b));
        assert_eq!(a.column_width, 189.0);
        b.columns = 4;
        assert!(apply(&mut a, &b));
        assert_eq!(a.column_width, 0.0);
    }

    /// Field frames on the active record only; plain fields on the other
    /// list rows; the record indicator follows its option.
    #[test]
    fn field_marks_and_indicator() {
        let (f, d) = (setup::FIELD_FRAMES, setup::DELINEATE);
        assert_eq!(
            field_marks(0, true, Some(1), Some(1), Some(0)),
            (false, false)
        );
        assert_eq!(
            field_marks(f, false, Some(1), Some(1), Some(1)),
            (true, false)
        );
        assert_eq!(
            field_marks(f, false, Some(2), Some(1), Some(1)),
            (false, false)
        );
        assert_eq!(field_marks(f, false, None, None, None), (false, false));
        assert_eq!(field_marks(d, true, Some(2), None, Some(1)), (false, true));
        assert_eq!(field_marks(d, true, Some(1), None, Some(1)), (false, false));
        assert_eq!(
            field_marks(d, false, Some(2), None, Some(1)),
            (false, false)
        );
        let mut l = Layout::default();
        assert!(record_indicator(&l));
        l.options |= setup::NO_RECORD_INDICATOR;
        assert!(!record_indicator(&l));
    }

    /// A layout opens in its default view the first time the window shows
    /// it, then in the view it was left in; a script changing the layout
    /// and the view at once keeps its view.
    #[test]
    fn default_view_on_first_visit() {
        let mut app = crate::ui_tests::shop_app();
        let inv = app.layout;
        let d = app.doc.as_mut().unwrap();
        let cl = d.layouts.iter().position(|l| l.name == "Clients").unwrap();
        d.layouts[cl].set_default_view(1);
        app.enforce_view();
        assert_eq!(app.view, View::Form);
        app.layout = cl;
        app.enforce_view();
        assert_eq!(app.view, View::List, "first visit: default view");
        app.view = View::Table;
        app.enforce_view();
        app.layout = inv;
        app.enforce_view();
        assert_eq!(app.view, View::Form);
        app.layout = cl;
        app.enforce_view();
        assert_eq!(app.view, View::Table, "the view it was left in");
        // Layout and view changed together (Go to Layout, View As).
        app.layout = inv;
        app.view = View::List;
        app.enforce_view();
        assert_eq!(app.view, View::List);
    }

    /// "Save record changes automatically" off: leaving a modified record
    /// asks; Don't Save reverts it, Cancel stays in it, Save commits it.
    #[test]
    fn ask_before_saving() {
        let mut app = crate::ui_tests::shop_app();
        let i = app.layout;
        app.doc.as_mut().unwrap().layouts[i].options |= setup::NO_AUTO_SAVE;
        let mut h = harness_for(app);
        h.run_steps(3);
        let value = |h: &egui_kittest::Harness<'_, App>| {
            let db = &h.state().doc.as_ref().unwrap().db;
            let t = db.tables.iter().find(|t| t.name == "Invoices").unwrap();
            let f = t.field_by_name("ClientId").unwrap().id;
            db.value(t.id, 0, f).to_text()
        };
        let before = value(&h);
        let leave = |h: &mut egui_kittest::Harness<'_, App>, button: &'static str| {
            crate::ui_tests::retype(h, 0, "7");
            h.key_press(egui::Key::Tab);
            h.run_steps(2);
            assert!(!h.state_mut().commit());
            h.run_steps(2);
            h.get_by_label(t(button)).click();
            h.run_steps(3);
        };
        leave(&mut h, "Cancel");
        assert_eq!(value(&h), "7");
        assert!(h.state().editing.is_some(), "Cancel: still modified");
        h.state_mut().revert_record();
        h.run_steps(2);
        leave(&mut h, "Don't Save");
        assert_eq!(value(&h), before);
        assert!(h.state().editing.is_none());
        leave(&mut h, "Save");
        assert_eq!(value(&h), "7");
        assert!(h.state().editing.is_none());
    }

    /// SCR-04 §2.1: a new trigger runs in Browse mode, one of a change of
    /// mode in all three. A parameter that is no calculation keeps the
    /// dialog, with its text. The Views tab shown changes nothing.
    #[test]
    fn setup_keeps_what_is_typed() {
        let mut app = crate::ui_tests::shop_app();
        app.enter_layout();
        let ds = app.designer.as_mut().unwrap();
        // A default view the layout does not offer.
        ds.layout.options = setup::USUAL | setup::NO_FORM;
        let before = ds.layout.clone();
        ds.open_setup();
        let mut h = harness_for(app);
        h.run_steps(3);
        let tab = |h: &mut egui_kittest::Harness<'_, App>, n| {
            h.get_by_role_and_label(egui::accesskit::Role::Tab, t(n))
                .click();
            h.run_steps(2);
        };
        tab(&mut h, "Views");
        let s = h.state().designer.as_ref().unwrap().setup.as_ref().unwrap();
        assert_eq!(s.layout.options, before.options);
        tab(&mut h, "Script Triggers");
        let s = h
            .state_mut()
            .designer
            .as_mut()
            .unwrap()
            .setup
            .as_mut()
            .unwrap();
        s.layout.triggers = vec![Trigger {
            event: ev::MODE_ENTER,
            script: 1,
            modes: mode::BROWSE,
            parameter: None,
        }];
        s.event = ev::MODE_ENTER;
        s.params.insert(ev::MODE_ENTER, "1 +".into());
        h.run_steps(2);
        h.get_by_label("OK").click();
        h.run_steps(3);
        // The message, over the dialog.
        h.get_all_by_label("OK").last().unwrap().click();
        h.run_steps(3);
        let s = h
            .state_mut()
            .designer
            .as_mut()
            .unwrap()
            .setup
            .as_mut()
            .unwrap();
        assert_eq!(s.params[&ev::MODE_ENTER], "1 +");
        s.params.clear();
        s.layout.triggers.clear();
        h.run_steps(2);
        // The boxes of the list: LAYOUT_ENTER's first, MODE_ENTER's after.
        for e in [ev::LAYOUT_ENTER, ev::MODE_ENTER] {
            let name = t(fmp12::triggers::event_name(e).unwrap());
            h.get_all_by_label(name).next().unwrap().scroll_to_me();
            h.run_steps(10);
            let y = h.get_all_by_label(name).next().unwrap().rect().center().y;
            // (The Inspector has boxes at that height too.)
            let x = h.get_all_by_label(name).next().unwrap().rect().left();
            let boxes = h.get_all_by_role(egui::accesskit::Role::CheckBox);
            let near = boxes.filter(|n| {
                let c = n.rect().center();
                (c.y - y).abs() < 8.0 && c.x < x && x - c.x < 40.0
            });
            near.collect::<Vec<_>>().pop().unwrap().click();
            h.run_steps(2);
        }
        let s = h.state().designer.as_ref().unwrap().setup.as_ref().unwrap();
        let modes: Vec<(u16, u32)> = (s.layout.triggers.iter())
            .map(|x| (x.event, x.modes))
            .collect();
        let all = mode::BROWSE | mode::FIND | mode::PREVIEW;
        assert_eq!(
            modes,
            [(ev::LAYOUT_ENTER, mode::BROWSE), (ev::MODE_ENTER, all)]
        );
    }

    /// SCH-08 §2.1: the menu set list opens Manage Custom Menus.
    #[test]
    fn menu_set_list_opens_custom_menus() {
        use egui_kittest::kittest::NodeT;
        let mut app = crate::ui_tests::shop_app();
        app.enter_layout();
        app.designer.as_mut().unwrap().open_setup();
        let mut h = harness_for(app);
        h.run_steps(3);
        h.get_all_by_role(egui::accesskit::Role::ComboBox)
            .find(|n| n.accesskit_node().value().as_deref() == Some(t("[File Default]")))
            .unwrap()
            .click();
        h.run_steps(2);
        h.get_by_label(t("Manage Custom Menus…")).click();
        h.run_steps(3);
        let ctx = h.ctx.clone();
        assert!(h.state().managing_menus(&ctx));
        assert!(h.state().designer.as_ref().unwrap().setup.is_some());
    }

    /// LAY-07 §2.3 (V08): a view a script sets stays though the layout does
    /// not offer it, until another layout is shown.
    #[test]
    fn a_scripts_view_stays() {
        let mut app = crate::ui_tests::shop_app();
        let i = app.layout;
        let l = &mut app.doc.as_mut().unwrap().layouts[i];
        l.options = setup::USUAL | setup::NO_FORM;
        l.set_default_view(2);
        app.enforce_view();
        assert!(app.view == View::Table);
        // (What the View As step's end leaves.)
        app.view = View::Form;
        for _ in 0..3 {
            app.enforce_view();
            assert!(app.view == View::Form);
        }
        assert_eq!(
            app.views_allowed(),
            [false, true, true],
            "the menu stays greyed"
        );
        let other = (0..2).find(|n| *n != i).unwrap();
        app.layout = other;
        app.enforce_view();
        app.layout = i;
        app.enforce_view();
        assert!(app.view == View::Table);
    }
}
