//! Tools › Script Debugger, as in FileMaker: while it is open a script
//! stops before its first step, and before every breakpoint set in the
//! Script Workspace, which the file keeps (SCR-02 v1.3.1 §2.6.1,
//! [`Step::breakpoint`]). Step, Step Into, Step Out, Run and Halt go on
//! from there; the window shows the current script with the next step
//! highlighted, the call stack and the last error. The Data Viewer's
//! "Current" tab lists the local variables of the stopped script.
//!
//! Built on the resumable run (`script::Run`): the run suspends with
//! `Suspend::Breakpoint` and resumes after `Run::set_stepping`. Its own OS
//! window on desktop, an in-page window in the browser and the UI tests.

use std::collections::BTreeSet;

use eframe::egui::{self, Align2, Color32, Stroke};
use fmp12::scripts::Step;
use script::text::{self, Names};
use script::{Answer, Stepping, Suspend};

use crate::chrome::rgb;
use crate::wpf::{self, INK, at};
use crate::{App, i18n, tr};

/// Viewport / window key of the debugger.
pub const KEY: &str = "script_debugger";

/// UI strings: English keys, French as FileMaker 26 shows them.
pub fn t(key: &'static str) -> &'static str {
    if !i18n::french() {
        return tr(key);
    }
    match key {
        "Step" => "Pas à pas principal",
        "Step Into" => "Pas à pas détaillé",
        "Step Out" => "Pas à pas sortant",
        "Run" => "Continuer",
        "Halt Script" => "Stop",
        "Edit Script" => "Modifier le script",
        "Set Next Step" => "Définir l'action suivante",
        "Enable Script Triggers" => "Activer les déclencheurs de script",
        "Open Data Viewer" => "Afficher le Visualiseur de données",
        "Authenticate Script" => "Authentifier le script",
        "Pause on error" => "Suspendre en cas d'erreur",
        "No error" => "Pas d'erreur",
        "Call Stack" => "Pile d'exécution",
        "Current Step" => "Étape actuelle",
        "Record is missing" => "Enregistrement manquant",
        "Last Error:" => "Dernière erreur :",
        "No script is paused." => "Aucun script en pause.",
        "Current" => "En cours",
        "Authenticate" => "Authentifier",
        "Watch the value of fields, variables and expressions." => {
            "Surveillez la valeur des rubriques, variables et expressions."
        }
        "Expression:" => "Expression :",
        "Refresh Values" => "Rafraîchir les valeurs",
        "Add Expression" => "Ajouter expression",
        "Duplicate Expression" => "Dupliquer expression",
        "Edit Expression" => "Modifier l'expression",
        "Delete Expression" => "Supprimer expression",
        "Watch" => "Surveiller",
        "Name" => "Nom",
        "Value" => "Valeur",
        k => tr(k),
    }
}

#[derive(Default)]
pub struct Debugger {
    /// Tools › Script Debugger: scripts stop in it while it is open.
    pub open: bool,
    /// Data Viewer: the "Current" tab is shown (else "Watch").
    pub current_tab: bool,
    /// « Suspendre en cas d'erreur » (VIS-61): copied to the run
    /// (`script::Run::pause_on_error`).
    pub pause_on_error: bool,
    /// The step selected in the list, for Set Next Step.
    pub selected: Option<usize>,
    /// The current step the lists last showed (script id, step): they
    /// scroll to a new one, and a new script drops the selection.
    shown: Option<(u32, usize)>,
    /// Disable Script Triggers, until the debugger closes
    /// ([`App::triggers_off`]).
    pub no_triggers: bool,
}

/// Tools › Debugging Controls: the commands that do not make a stopped
/// script go on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DebugCmd {
    NextStep,
    /// 🔸 Set or cleared on the step selected, else on the current one.
    Breakpoint,
    /// The paused script's (SCR-02 v1.2 §2.6.1); 🔸 not those of the
    /// scripts that called it.
    ClearBreakpoints,
    EditScript,
    /// Script triggers off, or on again.
    Triggers,
}

/// « [code] message » of « Dernière erreur : » (SCR-02 v1.1 §2.6).
///
/// ponytail: only the messages the spec quotes; others show the code
/// alone, until an error message table exists.
pub fn error_text(code: u32) -> String {
    match code {
        0 => format!("[0] {}", t("No error")),
        101 => format!("[101] {}", t("Record is missing")),
        c => format!("[{c}]"),
    }
}

impl App {
    /// Whether the account may see scripts run: the Script Debugger and the
    /// Data Viewer show their steps and variables, so the Script Workspace's
    /// rule. 🔸 What FileMaker shows a restricted account is not known.
    pub(crate) fn may_debug(&self) -> bool {
        self.engine.is_none() || self.may_edit_scripts()
    }

    /// Whether a run is stopped in the debugger.
    pub(crate) fn at_break(&self) -> bool {
        matches!(
            self.active.as_ref().map(|a| &a.wait),
            Some(Suspend::Breakpoint)
        )
    }

    /// Script triggers are turned off: only while the debugger is open
    /// (SCR-02 v1.3 §2.6.2) and for an account that may edit
    /// the scripts, whoever turned them off (a trigger can protect a file).
    pub(crate) fn triggers_off(&self) -> bool {
        self.debugger.open && self.debugger.no_triggers && self.may_edit_scripts()
    }

    /// A command of the debugger's toolbar or of Debugging Controls.
    pub(crate) fn debug_command(&mut self, c: DebugCmd) {
        let level = (self.active.as_ref())
            .filter(|_| self.at_break())
            .and_then(|a| a.run.stack().pop());
        match (c, level) {
            (DebugCmd::Triggers, _) => {
                self.debugger.no_triggers =
                    self.debugger.open && !self.triggers_off() && self.may_edit_scripts();
            }
            (_, None) => {}
            (DebugCmd::NextStep, Some(_)) => {
                if let (Some(a), Some(i)) = (self.active.as_mut(), self.debugger.selected.take()) {
                    a.run.set_next_step(i);
                }
            }
            (DebugCmd::Breakpoint, Some(l)) => {
                self.toggle_breakpoint((l.script, self.debugger.selected.unwrap_or(l.step)));
            }
            (DebugCmd::ClearBreakpoints, Some(l)) => {
                self.set_breakpoints(l.script, None);
            }
            (DebugCmd::EditScript, Some(l)) => self.open_workspace_on(l.script),
        }
    }

    fn toggle_breakpoint(&mut self, (script, step): (u32, usize)) {
        self.set_breakpoints(script, Some(step));
    }

    /// Flips the breakpoint of step `step` of the saved script `script`,
    /// or removes all of them (`None`): the script changes in the file, no
    /// question is asked (D22). Only for an account that may edit scripts.
    fn set_breakpoints(&mut self, script: u32, step: Option<usize>) {
        if !self.may_edit_scripts() {
            return;
        }
        let Some(e) = self.engine.as_mut() else {
            return;
        };
        let Some(s) = e.scripts.iter_mut().find(|s| s.id == script) else {
            return;
        };
        let ws = &mut self.workspace;
        let work = ws.scripts.iter_mut().find(|w| w.id == script);
        match step {
            Some(i) => {
                let Some(st) = s.steps.get_mut(i) else { return };
                // The working copy may have steps added or moved.
                let same = |w: &Step| (w.id, &w.raw, &w.params) == (st.id, &st.raw, &st.params);
                let work = work.and_then(|w| {
                    let at = if w.steps.get(i).is_some_and(same) {
                        i
                    } else {
                        w.steps.iter().position(same)?
                    };
                    w.steps.get_mut(at)
                });
                st.breakpoint = !st.breakpoint;
                if let Some(w) = work {
                    w.breakpoint = st.breakpoint;
                }
            }
            None => {
                let work = work.into_iter().flat_map(|w| &mut w.steps);
                for st in s.steps.iter_mut().chain(work) {
                    st.breakpoint = false;
                }
            }
        }
        self.dirty = true;
        self.give_breakpoints();
    }

    /// The saved scripts' breakpoints: (script id, step index).
    pub(crate) fn breakpoints(&self) -> BTreeSet<(u32, usize)> {
        let scripts = self.engine.iter().flat_map(|e| &e.scripts);
        scripts
            .flat_map(|s| (0..).zip(&s.steps).map(move |(i, st)| (s.id, i, st)))
            .filter(|(.., st)| st.breakpoint)
            .map(|(s, i, _)| (s, i))
            .collect()
    }

    /// Whether the paused script has a breakpoint to remove.
    pub(crate) fn paused_breakpoints(&self) -> bool {
        let a = self.active.as_ref().filter(|_| self.at_break());
        let l = a.and_then(|a| a.run.stack().pop());
        l.is_some_and(|l| self.breakpoints().iter().any(|b| b.0 == l.script))
    }

    /// The running script stops at the saved scripts' breakpoints.
    pub(crate) fn give_breakpoints(&mut self) {
        let b = self.breakpoints();
        if let Some(a) = self.active.as_mut() {
            a.run.breakpoints = b;
        }
    }

    /// Goes on from a breakpoint: `None` halts the script.
    pub fn debug_go(&mut self, how: Option<Stepping>, now: f64) {
        if !self.at_break() {
            return;
        }
        match how {
            Some(s) => {
                if let Some(a) = self.active.as_mut() {
                    a.run.set_stepping(s);
                }
                self.answer(Answer::Continue, now);
            }
            None => self.answer(Answer::Cancel, now),
        }
    }

    /// The debugger window (Tools › Script Debugger).
    pub fn debugger_window(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        // Another account may have logged in since it was opened.
        self.debugger.open = self.debugger.open && self.may_debug();
        if !self.debugger.open {
            // Closed, by its window or the menu: triggers fire again, also
            // when it is reopened, and a stopped script runs on, past its
            // breakpoints.
            self.debugger.no_triggers = false;
            if let Some(a) = self.active.as_mut() {
                a.run.set_debug(false);
            }
            if self.at_break() {
                self.answer(Answer::Continue, now);
            }
            return;
        }
        let paused = self.at_break();
        let stack = self
            .active
            .as_ref()
            .filter(|_| paused)
            .map(|a| a.run.stack())
            .unwrap_or_default();
        // Steps of the innermost script, as the Script Workspace shows them.
        let lines: Vec<(usize, String, bool)> = match (stack.last(), &self.engine, &self.doc) {
            (Some(l), Some(e), Some(d)) => e
                .scripts
                .iter()
                .find(|s| s.id == l.script)
                .map(|s| {
                    let names = Names {
                        db: &d.db,
                        scripts: &e.scripts,
                    };
                    s.steps
                        .iter()
                        .zip(text::indents(&s.steps))
                        .map(|(st, i)| {
                            (
                                i,
                                text::step_text_with(st, &names, i18n::french(), &|c| {
                                    crate::fr_names::display(&c)
                                }),
                                st.enabled,
                            )
                        })
                        .collect()
                })
                .unwrap_or_default(),
            _ => Vec::new(),
        };
        // Idle, the window shows « [0] Pas d'erreur » (SCR-02 v1.1 §2.6).
        let last_error = match &self.engine {
            Some(e) if paused => e.last_error(),
            _ => 0,
        };
        let current = stack.last().map(|l| (l.script, l.step));
        let moved = current != self.debugger.shown;
        if current.map(|c| c.0) != self.debugger.shown.map(|c| c.0) {
            self.debugger.selected = None;
        }
        self.debugger.shown = current;
        let selected = self.debugger.selected;
        let (triggers_off, may_edit) = (self.triggers_off(), self.may_edit_scripts());
        let breakpoints = self.breakpoints();
        let mut select = None;
        let mut go: Option<Option<Stepping>> = None;
        let mut toggle = None;
        let mut open = true;
        // The call stack names the file with its extension.
        let file = self.doc.as_ref().map_or(String::new(), |d| {
            if d.name.ends_with(".fmp12") {
                d.name.clone()
            } else {
                format!("{}.fmp12", d.name)
            }
        });
        let mut pause_on_error = self.debugger.pause_on_error;
        let mut extra = None;
        // VIS-61: a WPF window like the Script Workspace, 490 × 461 px.
        wpf::tool_window(
            ctx,
            KEY,
            t("Script Debugger"),
            [490.0, 461.0],
            &mut open,
            |ui| {
                let o = wpf::origin(ui);
                let p = ui.painter().clone();
                let flat = [rgb(0xF1F1F1), rgb(0xF1F1F1)];
                p.rect_filled(at(o, [1.0, 31.0, 490.0, 38.0]), 0.0, rgb(0xF1F1F1));
                // The toolbar: icon buttons 40 px apart, two more on the right.
                let tools: [(f32, &str, Option<Option<Stepping>>); 9] = [
                    (11.0, "Edit Script", None),
                    (51.0, "Run", Some(Some(Stepping::Run))),
                    (91.0, "Halt Script", Some(None)),
                    (131.0, "Step", Some(Some(Stepping::Over))),
                    (171.0, "Step Into", Some(Some(Stepping::Into))),
                    (211.0, "Step Out", Some(Some(Stepping::Out))),
                    (251.0, "Set Next Step", None),
                    (415.0, "Enable Script Triggers", None),
                    (453.0, "Open Data Viewer", None),
                ];
                for (i, (x, key, how)) in tools.into_iter().enumerate() {
                    let w = if i == 8 { 28.0 } else { 26.0 };
                    // Idle, only the triggers toggle and the Data Viewer
                    // (SCR-02 v1.1 §2.6). 🔸 The toggle is taken as
                    // Disable Script Triggers, blue while triggers fire.
                    let on = i == 8 || i == 7 && may_edit || i < 7 && paused;
                    let r = at(o, [x, 38.0, w, 26.0]);
                    let icon = |p: &egui::Painter, r: egui::Rect, ink: Color32| {
                        let blue = i == 7 && !triggers_off;
                        let ink = if blue { rgb(0x378EF7) } else { ink };
                        tool_icon(p, r.center(), i, ink);
                    };
                    if wpf::tool_button(ui, r, t(key), on, flat, icon).clicked() {
                        match how {
                            Some(h) => go = Some(h),
                            None => extra = Some(i),
                        }
                    }
                }
                // « Script: S »: FileMaker leaves « Script: » in English.
                let head = at(o, [1.0, 69.0, 469.0, 21.0]);
                p.rect_filled(at(o, [1.0, 69.0, 490.0, 21.0]), 0.0, rgb(0xFEFEFE));
                p.hline(head.x_range(), head.bottom() - 0.5, (1.0, rgb(0xC0C0C0)));
                let name = stack.last().map_or(String::new(), |l| l.name.clone());
                let title = format!("Script: {name}");
                let bold = crate::fonts::bold(ui.ctx(), 11.0);
                p.text(
                    head.min + egui::vec2(5.0, 4.0),
                    Align2::LEFT_TOP,
                    &title,
                    bold,
                    rgb(0x474747),
                );
                wpf::region(ui, head, &title);
                crate::fonts::note(
                    ui.ctx(),
                    ui.scope_id().with(("bc_region", title.as_str())),
                    "Segoe UI",
                    11.0,
                );
                wpf::tool_button(
                    ui,
                    at(o, [471.0, 72.0, 16.0, 16.0]),
                    t("Authenticate Script"),
                    // SCR-02 v1.1.1 §2.6: greyed in every state for a
                    // full-access account. 🔸 The states that enable it
                    // (a restricted account) are not known.
                    false,
                    [rgb(0xFDFDFD), rgb(0xFEFEFE)],
                    |p, r, ink| {
                        let c = r.center();
                        p.rect_filled(
                            egui::Rect::from_center_size(
                                c + egui::vec2(0.0, 2.0),
                                egui::vec2(8.0, 6.0),
                            ),
                            0.0,
                            ink,
                        );
                        p.circle_stroke(c + egui::vec2(2.0, -2.0), 2.5, (1.0, ink));
                    },
                );
                // The steps: line numbers in a grey gutter, the next one
                // highlighted with a green arrow; a click in the gutter sets a
                // breakpoint.
                let list = at(o, [1.0, 90.0, 490.0, 272.0]);
                p.rect_filled(list, 0.0, Color32::WHITE);
                p.rect_filled(at(o, [1.0, 90.0, 47.0, 272.0]), 0.0, wpf::BG);
                let ctx = ui.ctx().clone();
                let mono = |px| crate::fonts::mono(&ctx, px);
                let level = stack.last();
                scroll(
                    ui,
                    "dbg_steps",
                    list,
                    17.0 * lines.len() as f32,
                    |ui, top| {
                        let o = top - egui::vec2(1.0, 90.0);
                        let p = ui.painter().clone();
                        for (i, (indent, line, enabled)) in lines.iter().enumerate() {
                            let y = 90.0 + 17.0 * i as f32;
                            let row = at(o, [1.0, y, 490.0, 17.0]);
                            let current = level.is_some_and(|l| l.step == i);
                            if current && moved {
                                ui.scroll_to_rect(row, None);
                            }
                            if !ui.is_rect_visible(row) {
                                continue;
                            }
                            if current {
                                p.rect_filled(row, 0.0, rgb(0xCBE8F6));
                            } else if selected == Some(i) {
                                p.rect_filled(row, 0.0, rgb(0xE5F3FB));
                            }
                            let gutter = at(o, [1.0, y, 47.0, 17.0]);
                            if let Some(l) = level {
                                let id = ui.scope_id().with(("dbg_gutter", i));
                                if ui.interact(gutter, id, egui::Sense::click()).clicked() {
                                    toggle = Some((l.script, i));
                                }
                                if breakpoints.contains(&(l.script, i)) {
                                    p.circle_filled(
                                        at(o, [34.0, y + 8.5, 0.0, 0.0]).min,
                                        4.0,
                                        rgb(0xD03030),
                                    );
                                }
                            }
                            if current {
                                let a = at(o, [7.0, y + 3.0, 16.0, 11.0]);
                                p.add(egui::Shape::convex_polygon(
                                    vec![
                                        a.left_top(),
                                        a.left_top() + egui::vec2(11.0, 0.0),
                                        a.right_center(),
                                        a.left_top() + egui::vec2(11.0, 11.0),
                                        a.left_bottom(),
                                    ],
                                    rgb(0x44DB5E),
                                    Stroke::NONE,
                                ));
                                crate::chrome::region(ui, a, t("Current Step"));
                            } else {
                                let n = (i + 1).to_string();
                                let f = mono(11.0);
                                let r = at(o, [21.0, y + 1.0, 6.0 * n.len() as f32, 13.0]);
                                p.text(r.min, Align2::LEFT_TOP, &n, f, rgb(0x666666));
                                wpf::region(ui, r, &n);
                                crate::fonts::note(
                                    ui.ctx(),
                                    ui.scope_id().with(("bc_region", n.as_str())),
                                    "Consolas",
                                    11.0,
                                );
                            }
                            // As the Script Workspace (VIS-07): 7 px character
                            // cells, the leading and any trailing space included.
                            let s = line.as_str();
                            let ink = if *enabled { INK } else { rgb(0xA0A0A0) };
                            let f = mono(13.0);
                            let mut job = egui::text::LayoutJob::default();
                            ui.ctx().fonts_mut(|fs| {
                                let mut buf = [0; 4];
                                for c in s.chars() {
                                    let fmt = egui::TextFormat {
                                        font_id: f.clone(),
                                        color: ink,
                                        extra_letter_spacing: 7.0 - fs.glyph_width(&f, c),
                                        ..Default::default()
                                    };
                                    job.append(c.encode_utf8(&mut buf), 0.0, fmt);
                                }
                            });
                            let g = p.layout_job(job);
                            let x = 49.0 + 28.0 * *indent as f32;
                            let w = 7.0 * crate::workspace::line_cells(s) as f32;
                            let r = at(o, [x, y, w, 17.0]);
                            p.galley(r.min + egui::vec2(7.0, 1.0), g, ink);
                            // A click selects the step, for Set Next Step.
                            let resp = ui.interact(
                                r,
                                ui.scope_id().with(("bc_region", i, s)),
                                egui::Sense::click(),
                            );
                            resp.widget_info(|| {
                                egui::WidgetInfo::labeled(egui::Role::Group, true, s)
                            });
                            if resp.clicked() {
                                select = Some(i);
                            }
                            crate::fonts::note(
                                ui.ctx(),
                                ui.scope_id().with(("bc_region", i, s)),
                                "Consolas",
                                13.0,
                            );
                        }
                    },
                );
                // The status row.
                wpf::check(
                    ui,
                    o,
                    6.0,
                    368.0,
                    t("Pause on error"),
                    &mut pause_on_error,
                    true,
                );
                let le = t("Last Error:");
                wpf::text_in(ui, at(o, [174.0, 367.0, 87.0, 15.0]), le, le, INK);
                let err = error_text(last_error);
                let r = at(o, [264.0, 368.0, 224.0, 20.0]);
                wpf::text_in(ui, r, &err, &err, INK);
                // The pane splitter and the call stack.
                p.rect_filled(at(o, [1.0, 388.0, 490.0, 4.0]), 0.0, rgb(0xBFBFBF));
                p.rect_filled(at(o, [1.0, 392.0, 490.0, 20.0]), 0.0, rgb(0xFDFDFD));
                let cs = t("Call Stack");
                let bold = crate::fonts::bold(ui.ctx(), 10.0);
                let g = p.layout_no_wrap(cs.to_owned(), bold, rgb(0x474747));
                let r = egui::Rect::from_min_size(
                    at(o, [6.0, 395.0, 0.0, 0.0]).min,
                    egui::vec2(g.size().x.round(), 12.0),
                );
                p.galley(r.min - egui::vec2(0.0, 1.0), g, rgb(0x474747));
                wpf::region(ui, r, cs);
                crate::fonts::note(
                    ui.ctx(),
                    ui.scope_id().with(("bc_region", cs)),
                    "Segoe UI",
                    10.0,
                );
                let list = at(o, [1.0, 412.0, 490.0, 80.0]);
                p.rect_filled(list, 0.0, Color32::WHITE);
                crate::chrome::region(ui, list, &format!("liste {cs}"));
                scroll(
                    ui,
                    "dbg_stack",
                    list,
                    1.0 + 20.0 * stack.len() as f32,
                    |ui, top| {
                        let o = top - egui::vec2(1.0, 412.0);
                        let p = ui.painter().clone();
                        for (i, l) in stack.iter().rev().enumerate() {
                            let y = 413.0 + 20.0 * i as f32;
                            // The innermost script, first, is shown again.
                            if i == 0 && moved {
                                ui.scroll_to_rect(at(o, [2.0, y, 488.0, 20.0]), None);
                            }
                            if i == 0 {
                                let r = at(o, [2.0, y, 488.0, 20.0]);
                                p.rect_filled(r, 0.0, rgb(0xF6F6F6));
                                p.rect_stroke(
                                    r,
                                    0.0,
                                    (1.0, rgb(0xDADADA)),
                                    egui::StrokeKind::Inside,
                                );
                            }
                            let tri = at(o, [11.0, y + 6.0, 8.0, 8.0]);
                            p.add(egui::Shape::convex_polygon(
                                vec![tri.left_top(), tri.right_center(), tri.left_bottom()],
                                rgb(0x39B54A),
                                Stroke::NONE,
                            ));
                            crate::chrome::region(ui, tri, "vert");
                            let s = format!("{} - {file}", l.name);
                            wpf::text_in(ui, at(o, [23.0, y + 3.0, 470.0, 15.0]), &s, &s, INK);
                        }
                    },
                );
            },
        );
        self.debugger.pause_on_error = pause_on_error;
        if let Some(a) = self.active.as_mut() {
            a.run.pause_on_error = pause_on_error;
        }
        if select.is_some() {
            self.debugger.selected = select;
        }
        match extra {
            Some(0) => self.debug_command(DebugCmd::EditScript),
            Some(6) => self.debug_command(DebugCmd::NextStep),
            Some(7) => self.debug_command(DebugCmd::Triggers),
            Some(8) => self.data_viewer = true,
            _ => {}
        }
        if let Some(k) = toggle {
            self.toggle_breakpoint(k);
        }
        self.debugger.open = open;
        if !open {
            return self.debugger_window(ctx);
        }
        if let Some(how) = go {
            self.debug_go(how, now);
        }
    }

    /// Data Viewer › Current: the stopped script's local variables and
    /// the `$$` globals.
    pub fn data_viewer_current(&self, ui: &mut egui::Ui) {
        let mut rows: Vec<(String, String)> = self
            .active
            .as_ref()
            .map(|a| {
                a.run
                    .locals()
                    .into_iter()
                    .map(|(n, r, v)| (var_name(&n, r), v.to_text()))
                    .collect()
            })
            .unwrap_or_default();
        if let Some(e) = &self.engine {
            let mut g: Vec<_> = e
                .session
                .globals
                .iter()
                .map(|((n, r), v)| (var_name(n, *r as usize), v.to_text()))
                .collect();
            g.sort();
            rows.extend(g);
        }
        egui::Grid::new("dv_current")
            .striped(true)
            .num_columns(2)
            .show(ui, |ui| {
                ui.strong(t("Name"));
                ui.strong(t("Value"));
                ui.end_row();
                for (n, v) in rows {
                    ui.monospace(n);
                    ui.label(v.replace('\r', "\u{b6}"));
                    ui.end_row();
                }
            });
    }
}

/// Shows `rows`, `h` px high, in `list` with a vertical scroll bar when
/// they do not fit; `rows` gets where their top left corner is.
fn scroll(
    ui: &mut egui::Ui,
    salt: &str,
    list: egui::Rect,
    h: f32,
    rows: impl FnOnce(&mut egui::Ui, egui::Pos2),
) {
    let mut child = ui.new_child(egui::UiBuilder::new().id_salt(salt).max_rect(list));
    egui::ScrollArea::vertical()
        .id_salt(salt)
        .auto_shrink([false, false])
        .show(&mut child, |ui| {
            let size = egui::vec2(ui.available_width(), h);
            let (all, _) = ui.allocate_exact_size(size, egui::Sense::hover());
            rows(ui, all.min);
        });
}

/// The debugger toolbar's icon `i` (VIS-61's order), drawn by BaseCraft
/// around `c`.
fn tool_icon(p: &egui::Painter, c: egui::Pos2, i: usize, ink: Color32) {
    use egui::vec2;
    let s = Stroke::new(1.5, ink);
    let tri = |a: egui::Pos2| {
        egui::Shape::convex_polygon(
            vec![a, a + vec2(9.0, 6.0), a + vec2(0.0, 12.0)],
            ink,
            Stroke::NONE,
        )
    };
    match i {
        // A pencil.
        0 => {
            p.line_segment(
                [c + vec2(-6.0, 6.0), c + vec2(6.0, -6.0)],
                Stroke::new(3.0, ink),
            );
        }
        1 => {
            p.vline(c.x - 6.0, c.y - 6.0..=c.y + 6.0, Stroke::new(2.0, ink));
            p.add(tri(c + vec2(-3.0, -6.0)));
        }
        2 => {
            p.rect_filled(egui::Rect::from_center_size(c, vec2(12.0, 12.0)), 0.0, ink);
        }
        // Step over, into, out: an arrow and a line.
        3..=5 => {
            p.hline(c.x - 6.0..=c.x + 6.0, c.y + 6.0, s);
            let (a, b) = if i == 5 {
                (c + vec2(0.0, 3.0), c + vec2(0.0, -6.0))
            } else {
                (c + vec2(0.0, -6.0), c + vec2(0.0, 3.0))
            };
            p.arrow(a, b - a, s);
        }
        6 => {
            p.arrow(c + vec2(-6.0, 0.0), vec2(9.0, 0.0), s);
            for k in 0..3 {
                p.hline(c.x + 4.0..=c.x + 7.0, c.y - 4.0 + 4.0 * k as f32, s);
            }
        }
        7 => {
            p.circle_stroke(c, 5.0, s);
            p.circle_filled(c, 2.0, ink);
        }
        _ => {
            p.rect_stroke(
                egui::Rect::from_center_size(c, vec2(16.0, 12.0)),
                0.0,
                s,
                egui::StrokeKind::Inside,
            );
            p.text(
                c,
                Align2::CENTER_CENTER,
                "x=",
                egui::FontId::proportional(8.0),
                ink,
            );
        }
    }
}

/// `$x`, or `$x[2]` for another repetition.
fn var_name(n: &str, r: usize) -> String {
    if r == 1 {
        n.to_string()
    } else {
        format!("{n}[{r}]")
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use egui_kittest::kittest::Queryable;

    use super::*;

    /// A script longer than the list: the current step is brought into
    /// view, two steps with the same text are both shown, and the step
    /// selected in a script does not apply to the next one stopped.
    #[test]
    fn long_scripts_follow_the_current_step() {
        i18n::set_french(Some(false));
        let mut h = crate::ui_tests::harness_for(crate::ui_tests::shop_app());
        h.run_steps(3);
        let script = |id, name: &str, n: usize| {
            let mut s = fmp12::scripts::Script::default();
            (s.id, s.name) = (id, name.into());
            s.steps = vec![Step::new(fmp12::scripts::id::ALLOW_USER_ABORT); n];
            s
        };
        let e = h.state_mut().engine.as_mut().unwrap();
        e.scripts.push(script(905, "Long", 40));
        e.scripts.push(script(906, "Short", 3));
        h.state_mut().debugger.open = true;
        h.state_mut().pending_script = Some(905);
        h.run_steps(3);
        let line = "Allow User Abort [ Off ]";
        assert!(
            h.get_all_by_label(line).count() > 1,
            "same text, each shown"
        );
        assert!(h.query_by_label("40").is_none());
        h.state_mut().debugger.selected = Some(38);
        h.state_mut().debug_command(DebugCmd::NextStep);
        h.run_steps(4);
        // Line 39 is the current step: its neighbours are in view.
        h.get_by_label(t("Current Step"));
        h.get_by_label("38");
        assert!(h.query_by_label("5").is_none());
        // Another script: nothing is selected in it.
        h.state_mut().debugger.selected = Some(2);
        h.state_mut().debug_go(None, 0.0);
        h.state_mut().pending_script = Some(906);
        h.run_steps(3);
        assert_eq!(h.state().debugger.selected, None);
        i18n::set_french(None);
    }
}
