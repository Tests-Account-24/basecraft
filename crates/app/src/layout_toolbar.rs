//! Layout mode's toolbar as FileMaker 26 draws it on Windows (VIS-02 §4):
//! the layout book, New Layout/Report, the tools, Manage and the pane
//! buttons, at the measured places; and the dark layout bar's buttons.

use eframe::egui::{self, Align2, Color32, Pos2, Rect, Stroke};

use crate::chrome::{self, at, rgb};
use crate::design::{self, Tool};
use crate::i18n::{french, tr};
use crate::{App, toolbar::tx};

pub(crate) fn t(key: &'static str) -> &'static str {
    if !french() {
        return tr(key);
    }
    match key {
        "Layout toolbar" => "Barre d'outils de modèle",
        "Layout navigation" => "Navigation des modèles",
        "Previous layout" => "Modèle précédent",
        "Next layout" => "Modèle suivant",
        "Layout number" => "Numéro de modèle",
        "Layout slider" => "Curseur des modèles",
        "Layouts" => "Modèles",
        "Layout tools" => "Outils de modèle",
        "Pane buttons" => "Boutons de volets",
        "Show Objects pane" => "Afficher le volet Objets",
        "Show Inspector" => "Afficher l'inspecteur",
        "Selection tool" => "Sélection",
        "Text tool" => "Texte",
        "Line tool" => "Ligne",
        "Shape tool" => "Forme",
        "Field/Control tool" => "Rubrique/Contrôle",
        "Button tool" => "Bouton",
        "Button bar tool" => "Barre de boutons",
        "Tab control tool" => "Panneau à onglets",
        "Portal tool" => "Table externe",
        "Chart tool" => "Graphique",
        "Web viewer tool" => "Visualiseur Web",
        "Field tool" => "Rubrique",
        "Element tool" => "Elément",
        "Format painter" => "Pinceau de format",
        "Layout Setup" => "Paramètres de modèle",
        "Change layout theme" => "Changer de thème",
        "Grid and Guides" => "Grille et repères",
        "More tools" => "Autres outils",
        k => tx(k),
    }
}

/// One tool button: its place, label, the tools its ▾ offers (none: no
/// ▾), and its ink.
struct ToolButton {
    x: f32,
    w: f32,
    label: &'static str,
    tools: &'static [Tool],
    menu: bool,
    ink: u32,
}

const TOOLS: [ToolButton; 14] = [
    ToolButton {
        x: 423.0,
        w: 26.0,
        label: "Selection tool",
        tools: &[Tool::Select],
        menu: false,
        ink: 0x111111,
    },
    ToolButton {
        x: 455.0,
        w: 27.0,
        label: "Text tool",
        tools: &[Tool::Text],
        menu: true,
        ink: 0x666666,
    },
    ToolButton {
        x: 491.0,
        w: 27.0,
        label: "Line tool",
        tools: &[Tool::Line],
        menu: false,
        ink: 0x6F6F6F,
    },
    ToolButton {
        x: 518.0,
        w: 27.0,
        label: "Shape tool",
        // LAY-14 v1.1 §2.7: no separate rounded-rectangle tool.
        tools: &[Tool::Rect, Tool::RoundRect, Tool::Oval],
        menu: true,
        ink: 0x595959,
    },
    ToolButton {
        x: 560.0,
        w: 27.0,
        label: "Field/Control tool",
        tools: &[Tool::Field],
        menu: true,
        ink: 0x737373,
    },
    ToolButton {
        x: 596.0,
        w: 27.0,
        label: "Button tool",
        tools: &[Tool::Button, Tool::PopoverButton],
        menu: true,
        ink: 0x2C76B4,
    },
    ToolButton {
        x: 632.0,
        w: 27.0,
        label: "Button bar tool",
        tools: &[Tool::ButtonBar],
        menu: false,
        ink: 0x2795CA,
    },
    ToolButton {
        x: 659.0,
        w: 27.0,
        label: "Tab control tool",
        tools: &[Tool::TabControl, Tool::SlideControl],
        menu: true,
        ink: 0xB4B4B4,
    },
    ToolButton {
        x: 695.0,
        w: 27.0,
        label: "Portal tool",
        tools: &[Tool::Portal],
        menu: false,
        ink: 0xBFBFBF,
    },
    ToolButton {
        x: 722.0,
        w: 27.0,
        label: "Chart tool",
        tools: &[Tool::Chart],
        menu: false,
        ink: 0x4DC636,
    },
    ToolButton {
        x: 749.0,
        w: 27.0,
        label: "Web viewer tool",
        tools: &[Tool::WebViewer],
        menu: false,
        ink: 0x29A700,
    },
    ToolButton {
        x: 782.0,
        w: 27.0,
        label: "Field tool",
        tools: &[Tool::Field],
        menu: false,
        ink: 0x666666,
    },
    ToolButton {
        x: 809.0,
        w: 27.0,
        label: "Element tool",
        tools: &[],
        menu: false,
        ink: 0x666666,
    },
    ToolButton {
        x: 842.0,
        w: 26.0,
        label: "Format painter",
        tools: &[],
        menu: false,
        ink: 0x3E3B3D,
    },
];

/// A tool menu item: French or English as the UI.
fn menu_name(fr: &'static str, en: &'static str) -> &'static str {
    if french() { fr } else { en }
}

fn tool_name(tool: Tool) -> &'static str {
    match tool {
        Tool::Select => "Selection tool",
        Tool::Text => "Text tool",
        Tool::Line => "Line tool",
        Tool::Rect => "Rectangle tool",
        Tool::RoundRect => "Rounded rectangle tool",
        Tool::Oval => "Oval tool",
        Tool::Field => "Field tool",
        Tool::Button => "Button tool",
        Tool::PopoverButton => "Popover button tool",
        Tool::ButtonBar => "Button bar tool",
        Tool::TabControl => "Tab control tool",
        Tool::SlideControl => "Slide control tool",
        Tool::Portal => "Portal tool",
        Tool::Chart => "Chart tool",
        Tool::WebViewer => "Web viewer tool",
    }
}

/// A tool's icon in its 27 × 23 box.
fn tool_icon(p: &egui::Painter, r: Rect, b: &ToolButton, shown: Option<Tool>, c: Color32) {
    let m = r.center();
    let s = Stroke::new(1.3, c);
    let v = egui::vec2;
    match (b.label, shown) {
        ("Selection tool", _) => {
            p.add(egui::Shape::convex_polygon(
                vec![
                    m + v(-4.0, -7.0),
                    m + v(5.0, 2.0),
                    m + v(0.5, 2.0),
                    m + v(-4.0, 6.0),
                ],
                c,
                Stroke::NONE,
            ));
        }
        ("Text tool", _) => {
            p.hline((m.x - 6.0)..=(m.x + 6.0), m.y - 6.0, s);
            p.vline(m.x, (m.y - 6.0)..=(m.y + 7.0), s);
        }
        ("Line tool", _) => {
            p.line_segment([m + v(-6.0, -6.0), m + v(6.0, 6.0)], s);
        }
        ("Shape tool", Some(Tool::Oval)) => {
            p.circle_filled(m, 6.5, c);
        }
        ("Shape tool", Some(Tool::RoundRect)) => {
            p.rect_filled(Rect::from_center_size(m, v(13.0, 13.0)), 3.5, c);
        }
        ("Shape tool", _) => {
            p.rect_filled(Rect::from_center_size(m, v(13.0, 13.0)), 0.0, c);
        }
        ("Field/Control tool", _) => {
            p.rect_stroke(
                Rect::from_center_size(m, v(16.0, 10.0)),
                0.0,
                s,
                egui::StrokeKind::Inside,
            );
            p.hline((m.x - 5.0)..=(m.x + 2.0), m.y + 0.5, s);
        }
        ("Button tool", _) => {
            p.rect_filled(Rect::from_center_size(m, v(16.0, 9.0)), 4.0, c);
            p.hline(
                (m.x - 3.0)..=(m.x + 3.0),
                m.y,
                Stroke::new(1.0, Color32::WHITE),
            );
        }
        ("Button bar tool", _) => {
            for i in 0..3 {
                let x = m.x - 8.0 + 5.5 * i as f32;
                p.rect_filled(
                    Rect::from_min_size(egui::pos2(x, m.y - 4.0), v(5.0, 8.0)),
                    0.0,
                    c,
                );
            }
        }
        ("Tab control tool", _) => {
            p.rect_stroke(
                Rect::from_center_size(m + v(0.0, 2.0), v(16.0, 10.0)),
                0.0,
                s,
                egui::StrokeKind::Inside,
            );
            p.rect_filled(Rect::from_min_size(m + v(-8.0, -6.0), v(7.0, 4.0)), 0.0, c);
        }
        ("Portal tool", _) => {
            p.rect_stroke(
                Rect::from_center_size(m, v(16.0, 13.0)),
                0.0,
                s,
                egui::StrokeKind::Inside,
            );
            for i in 1..3 {
                p.hline((m.x - 8.0)..=(m.x + 8.0), m.y - 6.5 + 4.3 * i as f32, s);
            }
        }
        ("Chart tool", _) => {
            for (i, h) in [6.0, 10.0, 13.0].into_iter().enumerate() {
                let x = m.x - 7.0 + 5.0 * i as f32;
                p.rect_filled(
                    Rect::from_min_max(
                        egui::pos2(x, m.y + 6.5 - h),
                        egui::pos2(x + 4.0, m.y + 6.5),
                    ),
                    0.0,
                    c,
                );
            }
        }
        ("Web viewer tool", _) => {
            p.circle_stroke(m, 6.5, s);
            p.circle_filled(m, 3.5, c);
        }
        ("Field tool", _) => {
            p.rect_stroke(
                Rect::from_center_size(m, v(14.0, 12.0)),
                0.0,
                s,
                egui::StrokeKind::Inside,
            );
            p.line_segment([m + v(-3.0, 6.0), m + v(-3.0, 9.0)], s);
        }
        ("Element tool", _) => {
            p.rect_stroke(
                Rect::from_center_size(m, v(13.0, 13.0)),
                0.0,
                s,
                egui::StrokeKind::Inside,
            );
            p.hline((m.x - 6.5)..=(m.x + 6.5), m.y, s);
        }
        _ => {
            p.line_segment([m + v(-6.0, 6.0), m + v(4.0, -4.0)], Stroke::new(2.0, c));
            p.rect_filled(
                Rect::from_center_size(m + v(5.0, -5.0), v(5.0, 5.0)),
                1.0,
                c,
            );
        }
    }
}

impl App {
    /// Layout mode's status toolbar, from its top-left corner `o`, `w`
    /// wide.
    pub(crate) fn layout_toolbar(&mut self, ui: &mut egui::Ui, o: Pos2, w: f32) {
        let Some(doc) = self.doc.as_ref() else { return };
        let (count, pos) = (doc.layouts.len(), self.layout);
        chrome::region(ui, at(o, [3.0, 9.0, 264.0, 46.0]), t("Layout navigation"));
        let book = |on| if on { chrome::BOOK } else { chrome::BOOK_OFF };
        let mut go = None;
        let prev = pos > 0;
        if chrome::button(
            ui,
            at(o, [6.0, 9.0, 30.0, 29.0]),
            t("Previous layout"),
            prev,
            book(prev),
            |p, r, c| {
                chrome::chevron(p, r, false, c);
            },
        )
        .clicked()
        {
            go = Some(pos - 1);
        }
        let next = pos + 1 < count;
        if chrome::button(
            ui,
            at(o, [39.0, 9.0, 30.0, 29.0]),
            t("Next layout"),
            next,
            book(next),
            |p, r, c| {
                chrome::chevron(p, r, true, c);
            },
        )
        .clicked()
        {
            go = Some(pos + 1);
        }
        let rect = at(o, [78.0, 9.0, 71.0, 16.0]);
        let key = ui.scope_id().with("bc_layout_number");
        let mut s: String = ui
            .data(|d| d.get_temp(key))
            .unwrap_or_else(|| (pos + 1).to_string());
        let keep = ui.spacing().interact_size.y;
        ui.spacing_mut().interact_size.y = rect.height();
        let r = ui.put(
            rect,
            egui::TextEdit::singleline(&mut s)
                .id_salt("bc_layout_number")
                .frame(egui::Frame::NONE)
                .margin(egui::Margin {
                    left: 6,
                    right: 2,
                    top: 0,
                    bottom: 0,
                })
                .font(chrome::font(11.0))
                .align(egui::Align2::LEFT_CENTER)
                .min_size(rect.size())
                .desired_width(rect.width() - 8.0),
        );
        ui.spacing_mut().interact_size.y = keep;
        let r = r.on_hover_text(t("Layout number"));
        crate::fonts::note(ui.ctx(), r.id, "Segoe UI", 11.0);
        ui.painter().rect_stroke(
            rect,
            0.0,
            Stroke::new(1.0, chrome::BOX_BORDER),
            egui::StrokeKind::Inside,
        );
        if r.has_focus() {
            ui.data_mut(|d| d.insert_temp(key, s.clone()));
        } else {
            ui.data_mut(|d| d.remove::<String>(key));
        }
        if r.lost_focus()
            && ui.input(|i| i.key_pressed(egui::Key::Enter))
            && let Ok(n) = s.trim().parse::<usize>()
            && (1..=count).contains(&n)
        {
            go = Some(n - 1);
        }
        let rect = at(o, [75.0, 27.0, 78.0, 16.0]);
        let r = ui.interact(
            rect,
            ui.scope_id().with("bc_layout_slider"),
            egui::Sense::click_and_drag(),
        );
        r.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Slider, count > 1, t("Layout slider"))
        });
        let track = Rect::from_min_size(rect.min + egui::vec2(1.0, 6.0), egui::vec2(73.0, 3.0));
        ui.painter().rect_filled(track, 0.0, rgb(0xE6E6E6));
        let frac = if count > 1 {
            pos as f32 / (count - 1) as f32
        } else {
            0.0
        };
        let thumb = Rect::from_min_size(
            egui::pos2(
                track.left() + 4.0 + frac * (track.width() - 7.0),
                rect.top() + 4.0,
            ),
            egui::vec2(3.0, 6.0),
        );
        ui.painter().rect_filled(thumb, 0.0, chrome::BLUE);
        if count > 1
            && (r.dragged() || r.clicked())
            && let Some(p) = r.interact_pointer_pos()
        {
            let f = ((p.x - track.left()) / track.width()).clamp(0.0, 1.0);
            go = Some((f * (count - 1) as f32).round() as usize);
        }
        chrome::text(
            ui,
            at(o, [158.0, 9.0, 108.0, 15.0]),
            &count.to_string(),
            11.0,
            Color32::BLACK,
        );
        chrome::text(
            ui,
            at(o, [158.0, 24.0, 108.0, 15.0]),
            tr("Total"),
            11.0,
            Color32::BLACK,
        );
        // The caption's cell under the counts, as Browse mode's (VIS-01,
        // VIS-02: 191 × 18), the text drawn in it and cut to it. A value,
        // not a label: the Layouts menu is the one "Layouts".
        let cell = at(o, [158.0, 40.0, 191.0, 18.0]);
        let resp = ui.interact(
            cell,
            ui.scope_id().with("bc_layouts_caption"),
            egui::Sense::hover(),
        );
        resp.widget_info(|| {
            let mut info = egui::WidgetInfo::labeled(egui::Role::GenericContainer, true, "");
            info.label = None;
            info.current_text_value = Some(t("Layouts").to_owned());
            info
        });
        crate::fonts::note(ui.ctx(), resp.id, "Segoe UI", 11.0);
        chrome::label(
            &ui.painter().with_clip_rect(cell.intersect(ui.clip_rect())),
            o + egui::vec2(158.0, 47.0),
            Align2::LEFT_CENTER,
            t("Layouts"),
            11.0,
            Color32::BLACK,
        );
        // New Layout/Report: icon over caption.
        let (Some(ds), Some(d)) = (self.designer.as_mut(), self.doc.as_ref()) else {
            return;
        };
        let new = tr("New Layout/Report");
        let r = chrome::button(
            ui,
            at(o, [271.0, 9.0, 140.0, 46.0]),
            new,
            true,
            chrome::FLAT,
            |p, _, _| {
                let ic = at(o, [331.0, 15.0, 15.0, 15.0]);
                p.rect_stroke(
                    ic,
                    0.0,
                    Stroke::new(1.0, chrome::ICON),
                    egui::StrokeKind::Inside,
                );
                p.hline(
                    (ic.center().x - 3.5)..=(ic.center().x + 3.5),
                    ic.center().y,
                    Stroke::new(1.0, chrome::ICON),
                );
                p.vline(
                    ic.center().x,
                    (ic.center().y - 3.5)..=(ic.center().y + 3.5),
                    Stroke::new(1.0, chrome::ICON),
                );
                chrome::label(
                    p,
                    o + egui::vec2(274.0, 38.0),
                    Align2::LEFT_TOP,
                    new,
                    11.0,
                    Color32::BLACK,
                );
            },
        );
        crate::fonts::note(ui.ctx(), r.id, "Segoe UI", 11.0);
        if r.clicked() {
            ds.open_new_layout(d);
        }
        // The tools.
        chrome::region(ui, at(o, [423.0, 17.0, 447.0, 24.0]), t("Layout tools"));
        let current = ds.current_tool();
        for b in &TOOLS {
            let rect = at(o, [b.x, 18.0, b.w, 23.0]);
            // Two buttons without a tool: a new part, Format › Format Painter.
            let painter = b.label == "Format painter";
            let on = b.tools.contains(&current) || painter && ds.painter_armed();
            let shown = if b.tools.is_empty() {
                None
            } else if on {
                Some(current)
            } else if b.label == "Shape tool" {
                // The shape last chosen in its menu (LAY-14 v1.1 §2.7).
                Some(ds.shape_tool)
            } else {
                b.tools.first().copied()
            };
            let look = if on {
                chrome::Look {
                    fill: rgb(0x106CD5),
                    border: rgb(0x106CD5),
                    ink: rgb(0xDBF8FF),
                }
            } else {
                chrome::Look {
                    fill: Color32::WHITE,
                    border: rgb(0xDDDDDD),
                    ink: rgb(b.ink),
                }
            };
            let r = chrome::button(ui, rect, t(b.label), true, look, |p, r, c| {
                tool_icon(p, r, b, shown, c)
            });
            let r = r.on_hover_text(t(b.label));
            if b.tools.is_empty() && r.clicked() {
                if painter {
                    ds.toggle_painter();
                } else {
                    ds.open_part_setup();
                }
            }
            if let Some(tool) = shown.filter(|_| r.clicked()) {
                ds.set_tool(tool);
            }
            // A double-click locks the tool: it stays after drawing.
            if let Some(tool) = shown.filter(|_| r.double_clicked()) {
                ds.lock_tool(tool);
            }
            if b.menu {
                let arrow = at(o, [b.x + b.w, 18.0, 9.0, 23.0]);
                let look = chrome::Look {
                    fill: Color32::WHITE,
                    border: rgb(0xDDDDDD),
                    ink: rgb(0x111111),
                };
                let r = chrome::button(
                    ui,
                    arrow,
                    &format!("{} ▾", t(b.label)),
                    true,
                    look,
                    |p, r, c| {
                        chrome::arrow(p, r.center(), 5.0, c);
                    },
                );
                egui::Popup::menu(&r).show(|ui| {
                    // LAY-14 v1.1 §2.7 (G15): the shape tool's menu names
                    // the shapes; the text tool's adds Merge Field and
                    // Layout Calculation (LAY-09 §2.1.1, §2.1.4).
                    for &tool in b.tools {
                        let name = match tool {
                            Tool::Rect => menu_name("Rectangle", "Rectangle"),
                            Tool::RoundRect => menu_name("Rectangle arrondi", "Rounded Rectangle"),
                            Tool::Oval => menu_name("Ellipse", "Oval"),
                            Tool::Text => menu_name("Texte", "Text"),
                            t => tr(tool_name(t)),
                        };
                        if ui.selectable_label(shown == Some(tool), name).clicked() {
                            if b.label == "Shape tool" {
                                ds.shape_tool = tool;
                            }
                            ds.set_tool(tool);
                        }
                    }
                    if b.label == "Text tool" {
                        if ui
                            .selectable_label(false, menu_name("Rubrique de fusion", "Merge Field"))
                            .clicked()
                        {
                            ds.open_merge_field();
                        }
                        if ui
                            .selectable_label(
                                false,
                                menu_name("Calcul du modèle", "Layout Calculation"),
                            )
                            .clicked()
                        {
                            ds.open_layout_calc();
                        }
                    }
                });
            }
        }
        // Manage, and the pane buttons at the right.
        chrome::line(ui, at(o, [w - 133.0, 4.0, 1.0, 51.0]), chrome::SEPARATOR);
        let manage = crate::security_ui::t("Manage");
        let r = chrome::button(
            ui,
            at(o, [w - 117.0, 14.0, 28.0, 37.0]),
            manage,
            true,
            chrome::FLAT,
            |p, r, _| {
                let c = r.center_top() + egui::vec2(0.0, 9.0);
                for i in 0..8 {
                    let a = i as f32 * std::f32::consts::FRAC_PI_4;
                    let d = egui::vec2(a.cos(), a.sin());
                    p.line_segment([c + d * 4.0, c + d * 8.0], Stroke::new(2.5, Color32::BLACK));
                }
                p.circle_stroke(c, 4.5, Stroke::new(3.0, Color32::BLACK));
                p.circle_filled(c, 2.0, Color32::WHITE);
                chrome::label(
                    p,
                    r.center_bottom() - egui::vec2(0.0, 3.0),
                    Align2::CENTER_BOTTOM,
                    manage,
                    11.0,
                    Color32::BLACK,
                );
            },
        );
        crate::fonts::note(ui.ctx(), r.id, "Segoe UI", 11.0);
        chrome::region(ui, at(o, [w - 66.0, 17.0, 54.0, 24.0]), t("Pane buttons"));
        let blue = rgb(0x2E83D1);
        let (mut objects, mut inspector) = (ds.show_objects, ds.show_inspector);
        for (x, label, on, left) in [
            (w - 66.0, t("Show Objects pane"), &mut objects, true),
            (w - 42.0, t("Show Inspector"), &mut inspector, false),
        ] {
            let ink = if *on { blue } else { chrome::ICON_OFF };
            let look = chrome::Look {
                ink,
                ..chrome::FLAT
            };
            if chrome::button(
                ui,
                at(o, [x, 17.0, 24.0, 24.0]),
                label,
                true,
                look,
                |p, r, c| {
                    let b = r.shrink2(egui::vec2(3.0, 5.0));
                    p.rect_stroke(b, 0.0, Stroke::new(1.5, c), egui::StrokeKind::Inside);
                    let stripe = if left {
                        Rect::from_min_size(b.min, egui::vec2(5.0, b.height()))
                    } else {
                        Rect::from_min_size(
                            egui::pos2(b.right() - 5.0, b.top()),
                            egui::vec2(5.0, b.height()),
                        )
                    };
                    p.rect_filled(stripe, 0.0, c);
                },
            )
            .clicked()
            {
                *on = !*on;
            }
        }
        ds.show_objects = objects;
        ds.show_inspector = inspector;
        if let Some(i) = go.filter(|i| *i != pos) {
            self.leave_layout(design::Then::Switch(i));
        }
        self.manage_menu(&r);
    }

    /// The dark layout bar's buttons after the pop-up: Layout Setup's
    /// pencil; at the right Change Theme, the grid and its menu, Aa.
    pub(crate) fn layout_bar_buttons(&mut self, ui: &mut egui::Ui, o: Pos2, w: f32) {
        let bar = self.formatting_bar_on();
        let (Some(ds), Some(d)) = (self.designer.as_mut(), self.doc.as_ref()) else {
            return;
        };
        let dark = chrome::DARK_BUTTON;
        if chrome::button(
            ui,
            at(o, [199.0, 4.0, 22.0, 18.0]),
            t("Layout Setup"),
            true,
            dark,
            |p, r, c| {
                let s = Stroke::new(1.5, c);
                p.line_segment(
                    [
                        r.center() + egui::vec2(-4.0, 4.0),
                        r.center() + egui::vec2(4.0, -4.0),
                    ],
                    s,
                );
            },
        )
        .clicked()
        {
            ds.open_setup();
        }
        if chrome::button(
            ui,
            at(o, [w - 215.0, 4.0, 23.0, 18.0]),
            t("Change layout theme"),
            true,
            dark,
            |p, r, c| {
                let b = r.shrink2(egui::vec2(5.0, 4.0));
                p.rect_stroke(b, 0.0, Stroke::new(1.0, c), egui::StrokeKind::Inside);
                p.rect_filled(
                    Rect::from_min_size(b.min, egui::vec2(b.width(), 3.0)),
                    0.0,
                    c,
                );
            },
        )
        .clicked()
        {
            ds.open_change_theme(d);
        }
        let grid = ds.show_grid;
        if chrome::button(
            ui,
            at(o, [w - 177.0, 4.0, 20.0, 18.0]),
            t("Grid and Guides"),
            true,
            dark,
            |p, r, c| {
                let b = r.shrink2(egui::vec2(4.0, 3.0));
                let s = Stroke::new(1.0, if grid { c } else { c.gamma_multiply(0.6) });
                p.rect_stroke(b, 0.0, s, egui::StrokeKind::Inside);
                p.vline(b.center().x, b.y_range(), s);
                p.hline(b.x_range(), b.center().y, s);
            },
        )
        .clicked()
        {
            ds.show_grid = !ds.show_grid;
        }
        let r = chrome::button(
            ui,
            at(o, [w - 157.0, 4.0, 12.0, 18.0]),
            &format!("{} ▾", t("Grid and Guides")),
            true,
            dark,
            |p, r, c| {
                chrome::arrow(p, r.center(), 5.0, c);
            },
        );
        egui::Popup::menu(&r).show(|ui| {
            ui.checkbox(&mut ds.show_rulers, tr("Rulers"));
            ui.checkbox(&mut ds.show_grid, tr("Grid"));
            ui.checkbox(&mut ds.snap_grid, tr("Snap to grid"));
        });
        let aa = chrome::Look {
            ink: rgb(0xF1F1F1),
            ..dark
        };
        let r = chrome::button(
            ui,
            at(o, [w - 140.0, 4.0, 22.0, 18.0]),
            "Aa",
            bar,
            aa,
            |p, r, c| {
                let c2 = if bar { c } else { c.gamma_multiply(0.6) };
                p.text(
                    r.center() + egui::vec2(-2.5, 1.0),
                    Align2::CENTER_CENTER,
                    "A",
                    chrome::font(10.0),
                    c2,
                );
                p.text(
                    r.center() + egui::vec2(3.5, -1.5),
                    Align2::CENTER_CENTER,
                    "a",
                    chrome::font(8.0),
                    c2,
                );
            },
        );
        crate::fonts::note(ui.ctx(), r.id, "Segoe UI", 11.0);
        if r.clicked() {
            let ctx = ui.ctx().clone();
            self.run_menu(&ctx, crate::menus::Act::FormattingBar);
        }
    }
}
