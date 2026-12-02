//! Layout mode's panes as FileMaker 26 draws them on Windows (VIS-02):
//! the Objects pane at the left (Fields, Objects, Add-ons) and the
//! Inspector's tab icons and Position tab at the right, controls at the
//! measured places (points from the pane's top-left corner).

use super::kind;
use eframe::egui::{self, Align2, Color32, Pos2, Rect, Stroke};
use fmp12::layouts::anchor;

use super::{Align, Designer, Tab};
use crate::Doc;
use crate::chrome::{self, at, rgb};
use crate::i18n::{french, tr};

/// The Objects pane's width, its border included.
pub const OBJECTS_W: f32 = 285.0;
/// The Inspector's width, its border included.
pub const INSPECTOR_W: f32 = 273.0;

pub(crate) fn t(key: &'static str) -> &'static str {
    if !french() {
        return tr(key);
    }
    match key {
        "Fields" => "Rubriques",
        "Objects" => "Objets",
        "Add-ons" => "Extensions",
        "Search" => "Rechercher",
        "Clear search" => "Effacer la recherche",
        "Change view style" => "Changer style d'affichage",
        "Install add-on" => "Installer extension",
        "Help" => "Aide",
        "Click + to install an add-on in your custom app and drag it onto your layout." => {
            "Cliquez sur + pour installer une extension dans votre app personnalisée et la faire glisser dans votre modèle."
        }
        "Name" => "Nom",
        "Object name" => "Nom de l'objet",
        "Align Left Edges" => "Aligner à gauche",
        "Align Centers" => "Centrer horizontalement",
        "Align Right Edges" => "Aligner à droite",
        "Align Top Edges" => "Aligner en haut",
        "Align Middles" => "Centrer verticalement",
        "Align Bottom Edges" => "Aligner en bas",
        "Distribute Horizontally" => "Espacer horizontalement",
        "Distribute Vertically" => "Espacer verticalement",
        "Ungroup" => "Dissocier",
        "Group objects" => "Grouper",
        "Unlock" => "Déverrouiller",
        "Bring to Front" => "Premier plan",
        "Bring Forward" => "Avancer",
        "Send Backward" => "Reculer",
        "Send to Back" => "Arrière-plan",
        "Objects pane" => "Volet Objets",
        "Tooltip" => "Infobulle",
        "Size" => "Taille",
        "Autosizing" => "Dimensionnement automatique",
        "Arrange & Align" => "Organiser et aligner",
        "Sliding & visibility" => "Glissement et visibilité",
        "Align" => "Aligner",
        "Space" => "Espacer",
        "Resize" => "Redimensionner",
        "Group" => "Associer",
        "Arrange" => "Organiser",
        "Lock" => "Verrouiller",
        "Edit tooltip" => "Modifier l'infobulle",
        "Anchor top" => "Ancre haut",
        "Anchor left" => "Ancre gauche",
        "Anchor right" => "Ancre droite",
        "Anchor bottom" => "Ancre bas",
        // The tabs as VIS-27 to VIS-29 name them.
        "Styles" => "Style",
        "Appearance" => "Aspect",
        "Theme:" => "Thème :",
        "Styles:" => "Styles :",
        "Theme menu" => "Menu du thème",
        k => tr(k),
    }
}

/// Text in the panes' 9 pt (Inspector) or 12 pt (Objects pane).
fn text(ui: &egui::Ui, r: Rect, s: &str, px: f32, align: Align2) -> egui::Response {
    let id = ui
        .scope_id()
        .with(("bc_pane_text", s, r.min.x as i32, r.min.y as i32));
    let resp = ui.interact(r, id, egui::Sense::hover());
    resp.widget_info(|| words(s));
    let pos = align.pos_in_rect(&r);
    ui.painter()
        .text(pos, align, s, chrome::font(px), Color32::BLACK);
    crate::fonts::note(ui.ctx(), resp.id, "Segoe UI", px);
    resp
}

/// A caption's accessibility: its words as a value, so the controls'
/// names (and the menus') stay unique.
fn words(s: &str) -> egui::WidgetInfo {
    let mut info = egui::WidgetInfo::labeled(egui::Role::GenericContainer, true, s);
    info.label = None;
    info.current_text_value = Some(s.to_owned());
    info
}

/// A white box with a light border holding a one-line editor.
fn edit_box(
    ui: &mut egui::Ui,
    r: Rect,
    buf: &mut String,
    salt: impl std::hash::Hash + std::fmt::Debug,
) -> egui::Response {
    ui.painter().rect_filled(r, 0.0, Color32::WHITE);
    ui.painter().rect_stroke(
        r,
        0.0,
        Stroke::new(1.0, chrome::BOX_BORDER),
        egui::StrokeKind::Inside,
    );
    let keep = ui.spacing().interact_size.y;
    ui.spacing_mut().interact_size.y = r.height();
    let resp = ui.put(
        r,
        egui::TextEdit::singleline(buf)
            .id_salt(salt)
            .frame(egui::Frame::NONE)
            .margin(egui::Margin::symmetric(3, 0))
            .align(egui::Align2::LEFT_CENTER)
            .font(chrome::font(9.0))
            .text_color(Color32::BLACK)
            .min_size(r.size())
            .desired_width(r.width() - 6.0),
    );
    ui.spacing_mut().interact_size.y = keep;
    crate::fonts::note(ui.ctx(), resp.id, "Segoe UI", 9.0);
    resp
}

/// A section header: grey band, ▾ and the title (17 pt).
fn header(ui: &egui::Ui, r: Rect, title: &str) {
    let p = ui.painter();
    p.rect_filled(r, 0.0, rgb(0x979797));
    p.hline(r.x_range(), r.top() + 0.5, Stroke::new(1.0, rgb(0xCFCFCF)));
    chrome::arrow(
        p,
        r.left_center() + egui::vec2(6.0, 0.0),
        7.0,
        Color32::BLACK,
    );
    let id = ui.scope_id().with(("bc_header", title));
    let resp = ui.interact(r, id, egui::Sense::hover());
    resp.widget_info(|| words(title));
    crate::fonts::note(ui.ctx(), resp.id, "Segoe UI", 9.0);
    p.text(
        r.left_center() + egui::vec2(15.0, 0.0),
        Align2::LEFT_CENTER,
        title,
        chrome::font(9.0),
        Color32::BLACK,
    );
}

/// The Inspector's small icon buttons (23 × 24): `icon` drawn in grey,
/// lighter when disabled.
fn icon_button(
    ui: &egui::Ui,
    r: Rect,
    label: &str,
    enabled: bool,
    icon: impl FnOnce(&egui::Painter, Rect, Color32),
) -> bool {
    let look = chrome::Look {
        fill: chrome::PANE,
        border: chrome::PANE,
        ink: if enabled {
            rgb(0x828282)
        } else {
            rgb(0xB6B6B6)
        },
    };
    chrome::button(ui, r, label, enabled, look, |p, r, c| icon(p, r, c)).clicked()
}

/// Bars for the align and arrange icons: `(x, y, w, h)` in a 23 × 24 box.
fn bars(p: &egui::Painter, r: Rect, rects: &[[f32; 4]], c: Color32) {
    for &[x, y, w, h] in rects {
        p.rect_filled(
            Rect::from_min_size(r.min + egui::vec2(x, y), egui::vec2(w, h)),
            0.0,
            c,
        );
    }
}

impl Designer {
    /// The Objects pane (VIS-02 §6): Fields, Objects and Add-ons tabs, the
    /// search box, the list, + and ? at the bottom.
    pub fn objects_pane(&mut self, ui: &mut egui::Ui, doc: &Doc) {
        let full = ui.max_rect();
        let o = full.min;
        let ui = &mut ui.new_child(egui::UiBuilder::new().max_rect(full));
        chrome::region(ui, full, t("Objects"));
        let p = ui.painter();
        p.rect_filled(full, 0.0, Color32::WHITE);
        p.vline(
            full.right() - 0.5,
            full.y_range(),
            Stroke::new(1.0, rgb(0xACACAC)),
        );
        for (i, (name, x, w)) in [
            ("Fields", 11.0, 73.0),
            ("Objects", 84.0, 54.0),
            ("Add-ons", 138.0, 75.0),
        ]
        .into_iter()
        .enumerate()
        {
            let r = at(o, [x, 2.0, w, 32.0]);
            let on = self.objects_tab == i as u8;
            let resp = chrome::button(ui, r, t(name), true, chrome::FLAT, |p, r, _| {
                p.text(
                    r.center(),
                    Align2::CENTER_CENTER,
                    t(name),
                    chrome::font(12.0),
                    Color32::BLACK,
                );
                if on {
                    p.rect_filled(
                        Rect::from_min_size(
                            r.left_bottom() - egui::vec2(0.0, 2.0),
                            egui::vec2(r.width(), 2.0),
                        ),
                        0.0,
                        rgb(0x0078D7),
                    );
                }
            });
            crate::fonts::note(ui.ctx(), resp.id, "Segoe UI", 12.0);
            if resp.clicked() {
                self.objects_tab = i as u8;
            }
        }
        // Search box, its clear button; the view style button.
        let search = at(o, [21.0, 41.0, 215.0, 24.0]);
        chrome::region(ui, search, t("Search"));
        ui.painter().rect_stroke(
            search,
            0.0,
            Stroke::new(1.0, chrome::PANE),
            egui::StrokeKind::Inside,
        );
        chrome::glass(ui.painter(), at(o, [26.0, 46.0, 13.0, 13.0]), rgb(0x5B5B5B));
        let key = ui.scope_id().with("bc_objects_search");
        let mut q: String = ui.data(|d| d.get_temp(key)).unwrap_or_default();
        let hint = at(o, [43.0, 46.0, 173.0, 15.0]);
        let keep = ui.spacing().interact_size.y;
        ui.spacing_mut().interact_size.y = hint.height();
        let r = ui.put(
            hint,
            egui::TextEdit::singleline(&mut q)
                .id_salt("bc_objects_search")
                .frame(egui::Frame::NONE)
                .margin(egui::Margin::ZERO)
                .font(chrome::font(12.0))
                .min_size(hint.size())
                .desired_width(hint.width()),
        );
        ui.spacing_mut().interact_size.y = keep;
        if q.is_empty() {
            ui.painter().text(
                hint.left_center(),
                Align2::LEFT_CENTER,
                t("Search"),
                chrome::font(12.0),
                rgb(0x6D6D6D),
            );
        }
        let r = r.on_hover_text(t("Search"));
        crate::fonts::note(ui.ctx(), r.id, "Segoe UI", 12.0);
        ui.data_mut(|d| d.insert_temp(key, q.clone()));
        if chrome::button(
            ui,
            at(o, [218.0, 47.0, 12.0, 12.0]),
            t("Clear search"),
            !q.is_empty(),
            chrome::FLAT,
            |_, _, _| {},
        )
        .clicked()
        {
            ui.data_mut(|d| d.insert_temp(key, String::new()));
        }
        chrome::button(
            ui,
            at(o, [246.0, 43.0, 20.0, 20.0]),
            t("Change view style"),
            true,
            chrome::FLAT,
            |p, r, _| {
                for i in 0..4 {
                    p.hline(
                        (r.left() + 1.0)..=(r.right() - 1.0),
                        r.top() + 4.5 + 4.0 * i as f32,
                        Stroke::new(1.5, rgb(0x4B4B4B)),
                    );
                }
            },
        );
        // The list, between two lines.
        let line = Stroke::new(1.0, rgb(0xDDDDDD));
        ui.painter()
            .hline(full.left() + 1.0..=full.right() - 1.0, o.y + 70.5, line);
        let bottom = full.bottom() - 38.0;
        ui.painter()
            .hline(full.left() + 1.0..=full.right() - 1.0, bottom + 0.5, line);
        let list = Rect::from_min_max(
            o + egui::vec2(1.0, 71.0),
            egui::pos2(full.right() - 1.0, bottom),
        );
        let needle = q.to_lowercase();
        let mut lui =
            ui.new_child(egui::UiBuilder::new().max_rect(list.shrink2(egui::vec2(8.0, 4.0))));
        match self.objects_tab {
            0 => {
                let to = (self.layout.table_occurrence & 0xFFF) as u32;
                if let Some(tb) = doc.db.table_of(to) {
                    egui::ScrollArea::vertical()
                        .id_salt("bc_fields_list")
                        .show(&mut lui, |ui| {
                            for f in tb
                                .fields
                                .iter()
                                .filter(|f| f.name.to_lowercase().contains(&needle))
                            {
                                ui.label(egui::RichText::new(&f.name).size(12.0));
                            }
                        });
                }
            }
            1 => {
                egui::ScrollArea::vertical()
                    .id_salt("bc_objects_list")
                    .show(&mut lui, |ui| {
                        for x in self.layout.objects.iter().filter(|x| x.parent.is_none()) {
                            let name = if x.name.is_empty() {
                                kind_name(x.kind)
                            } else {
                                x.name.as_str()
                            };
                            if name.to_lowercase().contains(&needle) {
                                ui.label(egui::RichText::new(name).size(12.0));
                            }
                        }
                    });
            }
            _ => {
                let hint = t(
                    "Click + to install an add-on in your custom app and drag it onto your layout.",
                );
                let r = at(o, [23.0, 323.0, 240.0, 45.0]);
                let resp = ui.interact(
                    r,
                    ui.scope_id().with("bc_addons_hint"),
                    egui::Sense::hover(),
                );
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, hint));
                crate::fonts::note(ui.ctx(), resp.id, "Segoe UI", 12.0);
                let job = egui::text::LayoutJob {
                    halign: egui::Align::Center,
                    wrap: egui::text::TextWrapping::wrap_at_width(r.width()),
                    ..egui::text::LayoutJob::simple(
                        hint.into(),
                        chrome::font(12.0),
                        Color32::BLACK,
                        r.width(),
                    )
                };
                let g = ui.painter().layout_job(job);
                ui.painter()
                    .galley(egui::pos2(r.center().x, r.top()), g, Color32::BLACK);
            }
        }
        // + (install an add-on) and ? (help).
        let plus = chrome::Look {
            fill: rgb(0xDDDDDD),
            border: rgb(0x707070),
            ink: rgb(0x555555),
        };
        chrome::button(
            ui,
            at(o, [21.0, full.height() - 28.0, 22.0, 22.0]),
            t("Install add-on"),
            false,
            plus,
            |p, r, c| {
                let s = Stroke::new(1.0, c);
                p.hline((r.center().x - 5.0)..=(r.center().x + 5.0), r.center().y, s);
                p.vline(r.center().x, (r.center().y - 5.0)..=(r.center().y + 5.0), s);
            },
        );
        chrome::button(
            ui,
            at(o, [246.0, full.height() - 27.0, 20.0, 20.0]),
            t("Help"),
            false,
            chrome::FLAT,
            |p, r, _| {
                let c = rgb(0x545755);
                p.circle_stroke(r.center(), 8.0, Stroke::new(1.0, c));
                p.text(
                    r.center(),
                    Align2::CENTER_CENTER,
                    "?",
                    chrome::font(11.0),
                    c,
                );
            },
        );
    }

    /// The Inspector: its four tab icons (38 × 34), then the tab.
    pub fn inspector_pane(&mut self, ui: &mut egui::Ui, doc: &Doc) {
        let full = ui.max_rect();
        let o = full.min;
        let ui = &mut ui.new_child(egui::UiBuilder::new().max_rect(full));
        chrome::region(ui, full, tr("Inspector"));
        ui.painter().rect_filled(full, 0.0, chrome::PANE);
        ui.painter().vline(
            full.left() + 0.5,
            full.y_range(),
            Stroke::new(1.0, rgb(0xA0A0A0)),
        );
        for (i, (tab, name)) in [
            (Tab::Position, "Position"),
            (Tab::Styles, "Styles"),
            (Tab::Appearance, "Appearance"),
            (Tab::Data, "Data"),
        ]
        .into_iter()
        .enumerate()
        {
            let r = at(o, [53.0 + 38.0 * i as f32, 0.0, 38.0, 34.0]);
            let on = self.tab == tab;
            let ink = if on { rgb(0x237FE1) } else { rgb(0x6A6A6A) };
            let resp = chrome::button(ui, r, t(name), true, chrome::FLAT, |p, r, _| {
                tab_icon(p, r.center() - egui::vec2(0.0, 1.0), i, ink);
                if on {
                    p.rect_filled(
                        Rect::from_min_size(
                            r.left_bottom() - egui::vec2(0.0, 2.0),
                            egui::vec2(r.width(), 2.0),
                        ),
                        0.0,
                        rgb(0x0078D7),
                    );
                }
            });
            if resp.on_hover_text(t(name)).clicked() {
                self.tab = tab;
            }
        }
        let body = Rect::from_min_max(o + egui::vec2(1.0, 34.0), full.max);
        let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(body));
        egui::ScrollArea::vertical()
            .id_salt("bc_inspector")
            .auto_shrink(false)
            .show(&mut ui, |ui| {
                let ids: Vec<u64> = (self.layout.objects.iter())
                    .filter(|o| self.sel.contains(&o.id))
                    .map(|o| o.id)
                    .collect();
                if self.tab == Tab::Position && !ids.is_empty() {
                    self.position_fm(ui, doc, &ids);
                } else if self.tab == Tab::Styles && ids.len() == 1 {
                    self.styles_fm(ui, doc, &ids);
                } else {
                    egui::Frame::NONE
                        .inner_margin(egui::Margin::symmetric(8, 6))
                        .show(ui, |ui| self.inspector_body(ui, doc));
                }
            });
    }

    /// Inspector › Position as FileMaker lays it out: Name, Tooltip, the
    /// six boxes in points, the autosizing anchors, Arrange & Align, then
    /// Sliding & visibility.
    fn position_fm(&mut self, ui: &mut egui::Ui, doc: &Doc, ids: &[u64]) {
        let (o, w) = (
            ui.max_rect().min - egui::vec2(1.0, 34.0),
            ui.max_rect().width(),
        );
        // The fixed part, down to the fourth header (583 pt and the item
        // spacing), in a child: placed widgets move the cursor.
        let (fixed, _) = ui.allocate_exact_size(egui::vec2(w, 583.0), egui::Sense::hover());
        let outer = ui;
        let ui = &mut outer.new_child(egui::UiBuilder::new().max_rect(fixed));
        let id = ids[0];
        let Some(obj) = self.object(id).cloned() else {
            return;
        };
        let one = ids.len() == 1;
        header(ui, at(o, [1.0, 34.0, 256.0, 17.0]), tr("Position"));
        text(
            ui,
            at(o, [11.0, 65.0, 29.0, 12.0]),
            t("Name"),
            9.0,
            Align2::LEFT_CENTER,
        );
        let mut name = if one { obj.name.clone() } else { String::new() };
        let r = edit_box(
            ui,
            at(o, [55.0, 62.0, 195.0, 18.0]),
            &mut name,
            "bc_obj_name",
        );
        if r.on_hover_text(t("Object name")).changed() && one {
            self.touch("name");
            if let Some(x) = self.object_mut(id) {
                x.name = name;
            }
        }
        text(
            ui,
            at(o, [11.0, 87.0, 38.0, 12.0]),
            t("Tooltip"),
            9.0,
            Align2::LEFT_CENTER,
        );
        let tip = at(o, [55.0, 87.0, 168.0, 18.0]);
        chrome::region(ui, tip, t("Tooltip"));
        ui.painter().rect_filled(tip, 0.0, Color32::WHITE);
        ui.painter().rect_stroke(
            tip,
            0.0,
            Stroke::new(1.0, chrome::BOX_BORDER),
            egui::StrokeKind::Inside,
        );
        if one {
            let mut tui =
                ui.new_child(egui::UiBuilder::new().max_rect(tip.shrink2(egui::vec2(2.0, 0.0))));
            tui.spacing_mut().interact_size.y = tip.height();
            tui.visuals_mut().extreme_bg_color = Color32::WHITE;
            tui.visuals_mut().widgets.inactive.bg_stroke = Stroke::NONE;
            tui.style_mut().override_font_id = Some(chrome::font(9.0));
            self.calc_field(
                &mut tui,
                doc,
                id,
                "tooltip",
                |o| o.tooltip.as_ref(),
                |o, t| o.tooltip = t,
            );
        }
        let pencil = chrome::Look {
            fill: chrome::PANE,
            border: rgb(0xA0A0A0),
            ink: rgb(0x7F7F7F),
        };
        chrome::button(
            ui,
            at(o, [225.0, 87.0, 25.0, 18.0]),
            t("Tooltip"),
            false,
            pencil,
            |p, r, c| {
                let s = Stroke::new(1.5, c);
                p.line_segment(
                    [
                        r.center() + egui::vec2(-4.0, 5.0),
                        r.center() + egui::vec2(4.0, -5.0),
                    ],
                    s,
                );
            },
        );
        // Left, top, right, bottom, width, height (points).
        let abs = self.layout.absolute(&obj);
        let vals = [
            abs.left,
            abs.top,
            abs.right,
            abs.bottom,
            abs.right - abs.left,
            abs.bottom - abs.top,
        ];
        let names = ["Left", "Top", "Right", "Bottom", "Width", "Height"];
        let rows = [(117.0, "Position"), (155.0, ""), (198.0, "Size")];
        let mut set = None;
        for (row, (y, title)) in rows.into_iter().enumerate() {
            if !title.is_empty() {
                text(
                    ui,
                    at(o, [11.0, y + 3.0, 36.0, 12.0]),
                    t(title),
                    9.0,
                    Align2::LEFT_CENTER,
                );
            }
            for col in 0..2 {
                let i = row * 2 + col;
                let x = 55.0 + 96.0 * col as f32;
                let key = ui.scope_id().with(("bc_pos_box", i));
                let shown = format!("{}", (vals[i] * 10.0).round() / 10.0);
                let mut buf: String = ui
                    .data(|d| d.get_temp(key))
                    .unwrap_or_else(|| shown.clone());
                let r = edit_box(ui, at(o, [x, y, 55.0, 18.0]), &mut buf, ("bc_pos", i));
                if r.has_focus() {
                    ui.data_mut(|d| d.insert_temp(key, buf.clone()));
                } else {
                    ui.data_mut(|d| d.remove::<String>(key));
                }
                if r.lost_focus()
                    && let Ok(v) = buf.trim().replace(',', ".").parse::<f64>()
                    && v != vals[i]
                {
                    set = Some((i, v));
                }
                text(
                    ui,
                    at(o, [x + 56.0, y + 3.0, 31.0, 12.0]),
                    "pt",
                    9.0,
                    Align2::LEFT_CENTER,
                );
                text(
                    ui,
                    at(o, [x, y + 19.0, 55.0, 12.0]),
                    tr(names[i]),
                    9.0,
                    Align2::CENTER_CENTER,
                );
            }
        }
        if let Some((i, v)) = set.filter(|_| !Self::locked(&obj)) {
            self.set_position(id, i, v);
        }
        header(ui, at(o, [1.0, 239.0, 256.0, 17.0]), t("Autosizing"));
        self.anchors(ui, o, ids, &obj);
        header(ui, at(o, [1.0, 384.0, 256.0, 17.0]), t("Arrange & Align"));
        self.arrange_buttons(ui, o, ids.len());
        let ui = outer;
        let (h, _) = ui.allocate_exact_size(egui::vec2(w, 17.0), egui::Sense::hover());
        header(
            ui,
            Rect::from_min_size(h.min, egui::vec2(256.0, 17.0)),
            t("Sliding & visibility"),
        );
        egui::Frame::NONE
            .inner_margin(egui::Margin {
                left: 10,
                right: 8,
                top: 4,
                bottom: 8,
            })
            .show(ui, |ui| {
                ui.style_mut().override_font_id = Some(chrome::font(9.0));
                self.sliding(ui, ids, &obj);
                self.position_extra(ui, doc, ids, false);
            });
    }

    /// Inspector › Styles as FileMaker lays it out (VIS-27): the theme's
    /// name, « Styles : » and Show All, then the list of the theme's
    /// styles for the object's type, 25 pt rows under a grey header.
    fn styles_fm(&mut self, ui: &mut egui::Ui, doc: &Doc, ids: &[u64]) {
        let (o, w) = (
            ui.max_rect().min - egui::vec2(1.0, 34.0),
            ui.max_rect().width(),
        );
        let Some(obj) = self.object(ids[0]).cloned() else {
            return;
        };
        let theme = doc.db.themes.iter().find(|t| t.number == self.layout.theme);
        let style = fmp12::theme::ObjectStyle::parse(&obj.style_raw);
        let ty = style.object_type;
        // Named styles of the object's type (shapes share type 54), by name.
        let mut names: Vec<(String, String)> = theme
            .map(|t| {
                t.styles
                    .keys()
                    .filter(|(t2, n)| {
                        !n.is_empty() && (*t2 == ty || matches!(ty, 50..=53) && *t2 == 54)
                    })
                    .map(|(_, n)| {
                        let d = self.displays.get(n).cloned().unwrap_or_else(|| n.clone());
                        (d, n.clone())
                    })
                    .collect()
            })
            .unwrap_or_default();
        names.sort();
        names.dedup();
        names.insert(0, (tr("Default").to_string(), String::new()));
        let rows = names.len() as f32;
        let (_, _) = ui.allocate_exact_size(
            egui::vec2(w, 90.0 + 23.0 + 25.0 * rows.max(28.0) - 34.0),
            egui::Sense::hover(),
        );
        text(
            ui,
            at(o, [11.0, 40.0, 35.0, 12.0]),
            t("Theme:"),
            9.0,
            Align2::LEFT_CENTER,
        );
        text(
            ui,
            at(o, [51.0, 40.0, 165.0, 12.0]),
            theme.map_or("", |t| t.name.as_str()),
            9.0,
            Align2::LEFT_CENTER,
        );
        round_menu(ui, at(o, [226.0, 37.0, 16.0, 17.0]), t("Theme menu"));
        text(
            ui,
            at(o, [11.0, 64.0, 35.0, 12.0]),
            t("Styles:"),
            9.0,
            Align2::LEFT_CENTER,
        );
        let key = ui.scope_id().with("bc_styles_all");
        let mut all: bool = ui.data(|d| d.get_temp(key)).unwrap_or(false);
        if check(
            ui,
            at(o, [175.0, 64.0, 69.0, 15.0]),
            tr("Show All"),
            &mut all,
        ) {
            ui.data_mut(|d| d.insert_temp(key, all));
        }
        // The list: a white box, its header naming the object's type.
        let list = at(o, [11.0, 90.0, 240.0, 25.0 * rows.max(28.0)]);
        let p = ui.painter();
        p.rect_filled(list, 0.0, Color32::WHITE);
        p.rect_stroke(
            list,
            0.0,
            Stroke::new(1.0, rgb(0x828790)),
            egui::StrokeKind::Inside,
        );
        let head = at(o, [13.0, 92.0, 232.0, 18.0]);
        p.rect_filled(head, 0.0, PANE_HEADER);
        p.hline(
            head.x_range(),
            head.bottom() + 0.5,
            Stroke::new(1.0, rgb(0xB4B4B4)),
        );
        let kind = type_name(obj.kind);
        let resp = ui.interact(
            head,
            ui.scope_id().with("bc_styles_head"),
            egui::Sense::hover(),
        );
        resp.widget_info(|| words(kind));
        crate::fonts::note(ui.ctx(), resp.id, "Segoe UI", 9.0);
        p.text(
            head.left_center() + egui::vec2(12.0, 0.0),
            Align2::LEFT_CENTER,
            kind,
            chrome::font(9.0),
            rgb(0x808080),
        );
        let mut pick = None;
        for (i, (shown, name)) in names.iter().enumerate() {
            let r = at(o, [13.0, 111.0 + 25.0 * i as f32, 232.0, 24.0]);
            let on = *name == style.name;
            let resp = ui.interact(
                r,
                ui.scope_id().with(("bc_style_row", i)),
                egui::Sense::click(),
            );
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::ListItem, true, on, shown));
            crate::fonts::note(ui.ctx(), resp.id, "Segoe UI", 9.0);
            let p = ui.painter();
            p.rect_filled(r, 0.0, if on { rgb(0x0078D7) } else { Color32::WHITE });
            p.hline(
                r.x_range(),
                r.bottom() + 0.5,
                Stroke::new(1.0, chrome::PANE),
            );
            p.text(
                r.left_center() + egui::vec2(12.0, 0.0),
                Align2::LEFT_CENTER,
                shown,
                chrome::font(9.0),
                if on { Color32::WHITE } else { Color32::BLACK },
            );
            if on {
                let b = Rect::from_center_size(
                    r.right_center() - egui::vec2(14.0, 0.0),
                    egui::vec2(16.0, 16.0),
                );
                p.circle_filled(b.center(), 7.5, rgb(0xFCFCFC));
                chrome::arrow(p, b.center() + egui::vec2(0.0, 1.0), 7.0, rgb(0x787878));
            }
            if resp.clicked() {
                pick = Some(name.clone());
            }
        }
        if let Some(n) = pick {
            let d = self.displays.get(&n).cloned().unwrap_or_else(|| n.clone());
            self.set_styles(ids, "style", |s| fmp12::theme::with_style_name(s, &n, &d));
        }
    }

    /// Box `i` (left, top, right, bottom, width, height) of object `id`
    /// set to `v` points.
    fn set_position(&mut self, id: u64, i: usize, v: f64) {
        let Some(obj) = self.object(id).cloned() else {
            return;
        };
        self.touch("position");
        let abs = self.layout.absolute(&obj);
        let mut b = abs.clone();
        match i {
            0 => {
                b.right += v - b.left;
                b.left = v;
            }
            1 => {
                b.bottom += v - b.top;
                b.top = v;
            }
            2 => b.right = v.max(b.left),
            3 => b.bottom = v.max(b.top),
            4 => b.right = b.left + v.max(0.0),
            _ => b.bottom = b.top + v.max(0.0),
        }
        let (dy, dx) = (abs.top - obj.bounds.top, abs.left - obj.bounds.left);
        if let Some(x) = self.object_mut(id) {
            x.bounds = fmp12::layouts::Bounds {
                top: b.top - dy,
                left: b.left - dx,
                bottom: b.bottom - dy,
                right: b.right - dx,
            };
        }
    }

    /// The autosizing diagram: an object in a frame, a lock on each side
    /// (anchored: a line and a closed lock; else a grey open lock).
    fn anchors(&mut self, ui: &egui::Ui, o: Pos2, ids: &[u64], obj: &fmp12::layouts::LayoutObject) {
        let p = ui.painter();
        let frame = at(o, [16.0, 272.0, 136.0, 97.0]);
        p.rect_filled(frame, 0.0, Color32::WHITE);
        p.rect_stroke(
            frame,
            0.0,
            Stroke::new(1.0, rgb(0x989898)),
            egui::StrokeKind::Inside,
        );
        let inner = at(o, [52.0, 309.0, 65.0, 23.0]);
        p.rect_stroke(
            inner,
            0.0,
            Stroke::new(1.0, rgb(0x424242)),
            egui::StrokeKind::Inside,
        );
        for (bit, r, name, vertical) in [
            (
                anchor::TOP,
                at(o, [76.0, 273.0, 17.0, 36.0]),
                "Anchor top",
                true,
            ),
            (
                anchor::LEFT,
                at(o, [17.0, 312.0, 35.0, 17.0]),
                "Anchor left",
                false,
            ),
            (
                anchor::RIGHT,
                at(o, [117.0, 312.0, 35.0, 17.0]),
                "Anchor right",
                false,
            ),
            (
                anchor::BOTTOM,
                at(o, [76.0, 332.0, 17.0, 36.0]),
                "Anchor bottom",
                true,
            ),
        ] {
            let on = obj.options & bit != 0;
            let resp = ui.interact(
                r,
                ui.scope_id().with(("bc_anchor", bit)),
                egui::Sense::click(),
            );
            resp.widget_info(|| {
                egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, t(name))
            });
            let p = ui.painter();
            let c = r.center();
            if on {
                let s = Stroke::new(1.0, rgb(0x0E0E0E));
                if vertical {
                    p.vline(c.x, r.y_range(), s);
                } else {
                    p.hline(r.x_range(), c.y, s);
                }
                lock(p, c, true, rgb(0x0E0E0E));
            } else {
                lock(p, c, false, rgb(0xC0C0C0));
            }
            if resp.clicked() {
                self.touch("anchors");
                for x in self
                    .layout
                    .objects
                    .iter_mut()
                    .filter(|x| ids.contains(&x.id))
                {
                    x.options ^= bit;
                }
            }
        }
    }

    /// Align, Space, Resize, Group, Arrange and Lock: icon buttons in rows.
    fn arrange_buttons(&mut self, ui: &egui::Ui, o: Pos2, n: usize) {
        let label = |x: f32, y: f32, w: f32, s: &str| {
            text(ui, at(o, [x, y, w, 12.0]), s, 9.0, Align2::LEFT_CENTER);
        };
        label(10.0, 413.0, 31.0, t("Align"));
        label(155.0, 413.0, 40.0, t("Space"));
        let g = |x: f32, y: f32| at(o, [x, y, 23.0, 24.0]);
        let aligns = [
            (
                Align::Left,
                "Align Left Edges",
                [
                    [5.0, 5.0, 1.0, 14.0],
                    [7.0, 7.0, 10.0, 4.0],
                    [7.0, 13.0, 6.0, 4.0],
                ],
            ),
            (
                Align::HCenter,
                "Align Centers",
                [
                    [11.0, 5.0, 1.0, 14.0],
                    [6.0, 7.0, 11.0, 4.0],
                    [8.0, 13.0, 7.0, 4.0],
                ],
            ),
            (
                Align::Right,
                "Align Right Edges",
                [
                    [17.0, 5.0, 1.0, 14.0],
                    [6.0, 7.0, 10.0, 4.0],
                    [10.0, 13.0, 6.0, 4.0],
                ],
            ),
            (
                Align::Top,
                "Align Top Edges",
                [
                    [4.0, 5.0, 15.0, 1.0],
                    [6.0, 7.0, 4.0, 10.0],
                    [12.0, 7.0, 4.0, 6.0],
                ],
            ),
            (
                Align::VCenter,
                "Align Middles",
                [
                    [4.0, 11.0, 15.0, 1.0],
                    [6.0, 6.0, 4.0, 11.0],
                    [12.0, 8.0, 4.0, 7.0],
                ],
            ),
            (
                Align::Bottom,
                "Align Bottom Edges",
                [
                    [4.0, 18.0, 15.0, 1.0],
                    [6.0, 7.0, 4.0, 10.0],
                    [12.0, 11.0, 4.0, 6.0],
                ],
            ),
        ];
        for (i, (a, name, shape)) in aligns.into_iter().enumerate() {
            let x = [10.0, 32.0, 55.0, 82.0, 105.0, 127.0][i];
            if icon_button(ui, g(x, 428.0), t(name), n >= 2, |p, r, c| {
                bars(p, r, &shape, c)
            }) {
                self.align(a);
            }
        }
        for (i, name) in ["Distribute Horizontally", "Distribute Vertically"]
            .into_iter()
            .enumerate()
        {
            let shape = if i == 0 {
                [
                    [5.0, 7.0, 4.0, 10.0],
                    [14.0, 7.0, 4.0, 10.0],
                    [11.0, 5.0, 1.0, 14.0],
                ]
            } else {
                [
                    [6.0, 5.0, 11.0, 4.0],
                    [6.0, 14.0, 11.0, 4.0],
                    [4.0, 11.0, 15.0, 1.0],
                ]
            };
            if icon_button(
                ui,
                g(154.0 + 22.0 * i as f32, 428.0),
                t(name),
                n >= 3,
                |p, r, c| bars(p, r, &shape, c),
            ) {
                self.distribute(i == 0);
            }
        }
        label(10.0, 458.0, 85.0, t("Resize"));
        let resizes = [
            (false, true, false, "Resize to Smallest Width"),
            (true, true, false, "Resize to Largest Width"),
            (false, false, true, "Resize to Smallest Height"),
            (true, false, true, "Resize to Largest Height"),
            (false, true, true, "Resize to Smallest Width and Height"),
            (true, true, true, "Resize to Largest Width and Height"),
        ];
        for (i, (largest, wd, ht, name)) in resizes.into_iter().enumerate() {
            let x = [10.0, 32.0, 57.0, 80.0, 105.0, 127.0][i];
            let (bw, bh) = match (wd, ht, largest) {
                (true, false, l) => (if l { 15.0 } else { 9.0 }, 5.0),
                (false, true, l) => (5.0, if l { 15.0 } else { 9.0 }),
                (_, _, l) => {
                    if l {
                        (15.0, 12.0)
                    } else {
                        (9.0, 8.0)
                    }
                }
            };
            if icon_button(ui, g(x, 473.0), tr(name), n >= 2, |p, r, c| {
                bars(p, r, &[[4.0, 5.0, bw, bh], [4.0, 18.0, 15.0, 1.0]], c);
            }) {
                self.resize_to(largest, wd, ht);
            }
        }
        label(10.0, 512.0, 44.0, t("Group"));
        label(106.0, 512.0, 50.0, t("Arrange"));
        let grouped = self.group_selected();
        let groups: [(&str, bool, bool); 4] = [
            ("Group objects", n >= 2, true),
            ("Ungroup", grouped, false),
            ("Group 3", false, true),
            ("Group 4", false, false),
        ];
        for (i, (name, on, plus)) in groups.into_iter().enumerate() {
            let x = [10.0, 32.0, 55.0, 77.0][i];
            let label = if name.starts_with("Group ") {
                name
            } else {
                t(name)
            };
            let clicked = icon_button(ui, g(x, 527.0), label, on, |p, r, c| {
                let s = Stroke::new(1.0, c);
                p.rect_stroke(
                    r.shrink2(egui::vec2(5.0, 6.0)),
                    0.0,
                    s,
                    egui::StrokeKind::Inside,
                );
                if plus {
                    p.rect_filled(
                        Rect::from_center_size(r.center(), egui::vec2(5.0, 5.0)),
                        0.0,
                        c,
                    );
                }
            });
            if clicked && i == 0 {
                self.group();
            } else if clicked && i == 1 {
                self.ungroup();
            }
        }
        let arrange = [
            ("Bring to Front", true, true),
            ("Bring Forward", true, false),
            ("Send Backward", false, false),
            ("Send to Back", false, true),
        ];
        for (i, (name, front, all)) in arrange.into_iter().enumerate() {
            let x = [105.0, 127.0, 150.0, 172.0][i];
            if icon_button(ui, g(x, 527.0), t(name), n >= 1, |p, r, c| {
                let back = Rect::from_min_size(r.min + egui::vec2(5.0, 6.0), egui::vec2(9.0, 8.0));
                let fore = back.translate(egui::vec2(4.0, 4.0));
                let (a, b) = if front { (back, fore) } else { (fore, back) };
                p.rect_stroke(a, 0.0, Stroke::new(1.0, c), egui::StrokeKind::Inside);
                p.rect_filled(b, 0.0, c);
            }) {
                self.arrange_z(front, all);
            }
        }
        label(10.0, 557.0, 63.0, t("Lock"));
        let locked = self
            .sel
            .iter()
            .any(|i| self.object(*i).is_some_and(Self::locked));
        if icon_button(ui, g(10.0, 572.0), t("Lock"), n >= 1, |p, r, c| {
            lock(p, r.center(), true, c)
        }) {
            self.set_locked(true);
        }
        if icon_button(ui, g(32.0, 572.0), t("Unlock"), locked, |p, r, c| {
            lock(p, r.center(), false, c)
        }) {
            self.set_locked(false);
        }
    }

    /// Sliding & visibility: the checkboxes.
    fn sliding(&mut self, ui: &mut egui::Ui, ids: &[u64], obj: &fmp12::layouts::LayoutObject) {
        use fmp12::layouts::{HIDE_WHEN_PRINTING, SLIDE_LEFT, SLIDE_UP};
        for (bit, name) in [
            (SLIDE_LEFT, "Slide left"),
            (SLIDE_UP, "Slide up"),
            (HIDE_WHEN_PRINTING, "Hide when printing"),
        ] {
            let mut on = obj.options & bit != 0;
            if ui.checkbox(&mut on, tr(name)).changed() {
                self.touch(name);
                for x in self
                    .layout
                    .objects
                    .iter_mut()
                    .filter(|x| ids.contains(&x.id))
                {
                    if on {
                        x.options |= bit;
                    } else {
                        x.options &= !bit;
                    }
                }
            }
        }
    }
}

/// The header colour of the Inspector's lists.
const PANE_HEADER: Color32 = chrome::PANE;

/// An object's type as the Inspector's style list names it.
fn type_name(k: u64) -> &'static str {
    match (french(), k) {
        // VIS-27 measures a typographic apostrophe here.
        (true, kind::FIELD) => "Zone d\u{2019}édition",
        (false, kind::FIELD) => "Edit Box",
        _ => kind_name(k),
    }
}

/// The round ▾ menu button (16 × 17) named `name`.
fn round_menu(ui: &egui::Ui, r: Rect, name: &str) -> egui::Response {
    let resp = ui.interact(
        r,
        ui.scope_id().with(("bc_round_menu", name)),
        egui::Sense::click(),
    );
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    let p = ui.painter();
    p.circle(
        r.center(),
        7.5,
        rgb(0xFCFCFC),
        Stroke::new(1.0, rgb(0xC8C8C8)),
    );
    chrome::arrow(p, r.center() + egui::vec2(0.0, 1.0), 7.0, rgb(0x787878));
    resp
}

/// A 9 pt check box over `r`: its 13 pt box, then the caption; whether
/// it was toggled.
fn check(ui: &egui::Ui, r: Rect, label: &str, on: &mut bool) -> bool {
    let resp = ui.interact(
        r,
        ui.scope_id().with(("bc_check", label)),
        egui::Sense::click(),
    );
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, *on, label));
    crate::fonts::note(ui.ctx(), resp.id, "Segoe UI", 9.0);
    let b = Rect::from_min_size(
        egui::pos2(r.left(), (r.center().y - 6.5).floor()),
        egui::vec2(13.0, 13.0),
    );
    let p = ui.painter();
    if *on {
        p.rect_filled(b, 2.0, rgb(0x005FB8));
        p.line(
            vec![
                b.min + egui::vec2(3.0, 6.5),
                b.min + egui::vec2(5.5, 9.0),
                b.min + egui::vec2(10.0, 4.0),
            ],
            Stroke::new(1.3, Color32::WHITE),
        );
    } else {
        p.rect_filled(b, 2.0, Color32::WHITE);
        p.rect_stroke(
            b,
            2.0,
            Stroke::new(1.0, rgb(0x5D5D5D)),
            egui::StrokeKind::Inside,
        );
    }
    p.text(
        egui::pos2(r.left() + 17.0, r.center().y),
        Align2::LEFT_CENTER,
        label,
        chrome::font(9.0),
        Color32::BLACK,
    );
    if resp.clicked() {
        *on = !*on;
    }
    resp.clicked()
}

/// An unnamed object in the Objects pane: its kind.
fn kind_name(k: u64) -> &'static str {
    tr(match k {
        kind::FIELD => "Field",
        kind::TEXT => "Text",
        kind::PORTAL => "Portal",
        kind::BUTTON => "Button",
        kind::GROUP => "Group",
        kind::TAB_CONTROL => "Tab Control",
        _ => "Object",
    })
}

/// A padlock centred at `c`, closed or open.
fn lock(p: &egui::Painter, c: Pos2, closed: bool, color: Color32) {
    let body = Rect::from_center_size(c + egui::vec2(0.0, 2.0), egui::vec2(7.0, 5.0));
    p.rect_filled(body, 0.0, color);
    let s = Stroke::new(1.0, color);
    let top = body.top();
    let (l, r) = (body.left() + 1.5, body.right() - 1.5);
    let right_end = if closed { top } else { top - 2.0 };
    p.line_segment([egui::pos2(l, top), egui::pos2(l, top - 2.5)], s);
    p.line_segment([egui::pos2(r, right_end), egui::pos2(r, top - 2.5)], s);
    p.hline(l..=r, top - 3.0, s);
}

/// The Inspector's tab icons: ruler, brushes, palette, cylinder.
fn tab_icon(p: &egui::Painter, c: Pos2, i: usize, color: Color32) {
    let s = Stroke::new(1.3, color);
    match i {
        0 => {
            let a = c + egui::vec2(-7.0, 5.0);
            let b = c + egui::vec2(5.0, -7.0);
            let d = egui::vec2(3.0, 3.0);
            p.line_segment([a, b], s);
            p.line_segment([a + d, b + d], s);
            p.line_segment([a, a + d], s);
            p.line_segment([b, b + d], s);
        }
        1 => {
            p.line_segment([c + egui::vec2(-7.0, -7.0), c + egui::vec2(7.0, 7.0)], s);
            p.line_segment([c + egui::vec2(7.0, -7.0), c + egui::vec2(-7.0, 7.0)], s);
            p.circle_stroke(c + egui::vec2(-5.0, 5.0), 2.0, s);
            p.circle_stroke(c + egui::vec2(5.0, 5.0), 2.0, s);
        }
        2 => {
            p.circle_stroke(c, 7.5, s);
            for d in [
                egui::vec2(-3.0, -3.0),
                egui::vec2(2.0, -4.0),
                egui::vec2(4.0, 1.0),
            ] {
                p.circle_filled(c + d, 1.3, color);
            }
        }
        _ => {
            let w = 6.0;
            for y in [-6.0, 6.0] {
                p.add(egui::Shape::ellipse_stroke(
                    c + egui::vec2(0.0, y),
                    egui::vec2(w, 2.0),
                    s,
                ));
            }
            p.vline(c.x - w, (c.y - 6.0)..=(c.y + 6.0), s);
            p.vline(c.x + w, (c.y - 6.0)..=(c.y + 6.0), s);
        }
    }
}
