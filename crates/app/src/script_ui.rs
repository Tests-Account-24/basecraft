//! The application side of script steps the engine cannot do alone
//! (`script::Suspend::Ui`): Open URL and Send Mail behind a confirmation,
//! Sort Records with dialog, Insert from Index, Get Folder Path, Print
//! (to PDF), Save Records as PDF / Excel, Export Field Contents, Save a
//! Copy as, Import / Export Records, New / Open / Close File, Adjust
//! Window, writes of the data file steps outside the file's folder, PDF
//! documents. The run waits until the answer is ready.

use eframe::egui;
use script::{Adjust, Answer, UiRequest};

use crate::{App, i18n, tr};

pub fn t(key: &'static str) -> &'static str {
    if !i18n::french() {
        return tr(key);
    }
    match key {
        "“Open URL” Options" => "Options « Ouvrir URL »",
        "Insert from Index" => "Insérer d'après l'index",
        "The pages cannot be added to this PDF: it is protected, damaged or of a kind BaseCraft cannot add to. It was not changed." => {
            "Impossible d'ajouter les pages à ce PDF : il est protégé, endommagé ou d'un type auquel BaseCraft ne peut rien ajouter. Il n'a pas été modifié."
        }
        "OK" => "OK",
        "Cancel" => "Annuler",
        "Write a file" => "Écrire un fichier",
        "A script wants to write outside the file's folder:" => {
            "Un script veut écrire hors du dossier du fichier :"
        }
        "Allow" => "Autoriser",
        k => tr(k),
    }
}

/// File commands done once the script has ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum After {
    New,
    Open,
    Close,
}

#[derive(Default)]
pub struct State {
    /// Insert from Index: the value picked.
    pick: Option<usize>,
    /// Sort Records [With dialog]: the dialog was opened.
    sort_open: bool,
    pub after: Option<After>,
    /// Last URL handed to the OS (tests).
    pub opened: Option<String>,
    /// Last print job: the PDF file and whether it went to the viewer
    /// (with dialog) rather than the default printer (tests).
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub printed: Option<(std::path::PathBuf, bool)>,
    /// Data file steps: the file's folder, writes the user agreed to.
    pub disk: script::files::Disk,
    /// File › Print…'s own controls while its dialog is open.
    pub print_dialog: Option<PrintChoice>,
    /// File › Print Setup…: the choice while its dialog is open.
    pub page_setup: Option<print::PageSetup>,
    /// The Print Setup step opened the dialog; `setup_done`: it closed,
    /// with OK or not.
    setup_open: bool,
    setup_done: Option<bool>,
    /// What the last [`App::save_to`] gave (0, or the step's error), and
    /// whether Save a Copy as waits for it.
    pub(crate) saved: Option<u32>,
    saving: bool,
    /// A step opened this dialog: the script waits until it closes
    /// (SCR-25 §2.7).
    step_dialog: Option<script::AppDialog>,
}

/// PRN-01 v1.9 §2.8: « Imprimer : ».
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PrintRecords {
    /// *Enregistrements en cours d'utilisation*: the found set.
    #[default]
    Found,
    /// *Enregistrement courant*.
    Current,
    /// *Enregistrements vierges avec rubriques*: one record, empty.
    Blank,
}

/// FileMaker's own controls of the Print dialog (PRN-01 v1.9 §2.8); the
/// rest (printer, range, copies) is the system viewer's Print dialog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrintChoice {
    pub records: PrintRecords,
    /// The blank-record style: 0 *telles quelles* (default), 1
    /// *encadrées*, 2 *soulignées*, 3 *avec espace texte réservé*.
    pub blank_style: usize,
    /// « Numéroter les pages à partir de : », `1` by default.
    pub first_page: String,
    /// A step's stored page range (PRN-02 v1.5 §2.1b); `None`: all.
    pub pages: Option<(usize, usize)>,
    /// A Print step's stored paper; `None`: the file's.
    pub setup: Option<print::PageSetup>,
}

impl PrintChoice {
    /// The Save Records as PDF step's stored source (PRN-02 v1.4 §2.1a):
    /// 2 the current record, 3–6 a blank record as formatted, with boxes,
    /// underlines, placeholder text; anything else the found set.
    pub fn of_pdf_source(v: u16) -> Self {
        let records = match v {
            2 => PrintRecords::Current,
            3..=6 => PrintRecords::Blank,
            _ => PrintRecords::Found,
        };
        Self {
            records,
            blank_style: usize::from(v.saturating_sub(3)).min(3),
            ..Self::default()
        }
    }
}

impl Default for PrintChoice {
    fn default() -> Self {
        Self {
            records: PrintRecords::Found,
            blank_style: 0,
            first_page: "1".into(),
            pages: None,
            setup: None,
        }
    }
}

/// The blank-record styles, French and English.
const BLANK_STYLES: [(&str, &str); 4] = [
    ("telles quelles", "as formatted"),
    ("encadrées", "with boxes"),
    ("soulignées", "with underlines"),
    ("avec espace texte réservé", "with placeholder text"),
];

fn l(fr: &'static str, en: &'static str) -> &'static str {
    if i18n::french() { fr } else { en }
}

/// The Print step.
pub(crate) const PRINT: u16 = 43;

/// A step's error message, with its buttons.
pub(crate) fn alert(message: &str, buttons: &[&str]) -> script::Dialog {
    script::Dialog {
        title: "BaseCraft".into(),
        message: message.into(),
        buttons: buttons.iter().map(|b| b.to_string()).collect(),
        ..Default::default()
    }
}

/// SCR-05 v1.1 §2.1: the alerts of a step's error with error capture
/// off. 503 (and the codes the spec has not shown) give none.
pub(crate) fn error_alerts(code: u32) -> Vec<script::Dialog> {
    match code {
        104 => vec![
            alert(
                l(
                    "Ce script n'existe pas ou a été supprimé.",
                    "This script does not exist or has been deleted.",
                ),
                &["OK"],
            ),
            alert(
                l(
                    "L'action précédente du script “Exécuter script” n'a pu être effectuée suite à une erreur. Continuer l'exécution du script ?",
                    "The previous script step, “Perform Script”, could not be completed because of an error. Continue running the script?",
                ),
                &[l("Continuer", "Continue"), l("Annuler", "Cancel")],
            ),
        ],
        201 => vec![alert(
            l(
                "Impossible d'effectuer cette opération car cette rubrique n'est pas modifiable.",
                "This operation could not be completed because the target field is not modifiable.",
            ),
            &["OK"],
        )],
        _ => Vec::new(),
    }
}

/// Schemes Open URL hands to the OS.
const SCHEMES: [&str; 4] = ["http:", "https:", "mailto:", "ftp:"];

impl App {
    /// Does what `r` asks; the answer once done (`None`: next frame).
    pub fn ui_request(&mut self, ctx: &egui::Context, r: &UiRequest) -> Option<Answer> {
        match r {
            UiRequest::OpenUrl { url, .. } => self.confirm_url(ctx, url),
            UiRequest::Sort => {
                if !self.steps_ui.sort_open {
                    self.steps_ui.sort_open = true;
                    self.m5.script_sort = None;
                    self.open_sort(true);
                }
                let ok = self.m5.script_sort.take()?;
                self.steps_ui.sort_open = false;
                Some(if ok { Answer::Continue } else { Answer::Cancel })
            }
            UiRequest::Index { values } => self.pick_index(ctx, values),
            UiRequest::FolderPath { title, .. } => Some(pick_folder(title)),
            // PRN-02 v1.5 §2.1b: the stored first page number and range.
            UiRequest::Print {
                dialog,
                first_page,
                pages,
                setup,
            } => {
                let c = PrintChoice {
                    first_page: first_page.to_string(),
                    pages: *pages,
                    setup: *setup,
                    ..PrintChoice::default()
                };
                self.print_as(ctx, *dialog, &c);
                Some(Answer::Continue)
            }
            // PRN-01 v1.9 §2.8: BaseCraft's own Print Setup dialog, on the
            // step's stored setup if any; without dialog that one is set.
            UiRequest::PrintSetup { dialog, setup } => {
                if !dialog {
                    if let Some(s) = setup {
                        self.set_page_setup(*s);
                    }
                    return Some(Answer::Continue);
                }
                if !self.steps_ui.setup_open {
                    self.steps_ui.setup_open = true;
                    self.steps_ui.setup_done = None;
                    self.open_page_setup();
                    if setup.is_some() {
                        self.steps_ui.page_setup = *setup;
                    }
                }
                let ok = self.steps_ui.setup_done.take()?;
                self.steps_ui.setup_open = false;
                Some(if ok { Answer::Continue } else { Answer::Cancel })
            }
            // SCR-25 §2.7: the script waits while Manage Database is open.
            UiRequest::Dialog(d) if self.steps_ui.step_dialog == Some(*d) => {
                if self.step_dialog_open(ctx, *d) {
                    return None;
                }
                self.steps_ui.step_dialog = None;
                Some(Answer::Continue)
            }
            UiRequest::Dialog(d) => {
                match d {
                    script::AppDialog::ScriptWorkspace => {
                        self.open_workspace();
                        crate::focus_tool_window(ctx, crate::workspace::KEY);
                    }
                    script::AppDialog::Preferences => self.prefs = Some(crate::prefs::get()),
                    script::AppDialog::FindReplace => self.open_find_replace(),
                    script::AppDialog::EditSavedFinds => self.open_finds_manager(),
                    d => self.open_step_dialog(ctx, *d),
                }
                if self.step_dialog_open(ctx, *d) {
                    self.steps_ui.step_dialog = Some(*d);
                    return None;
                }
                Some(Answer::Continue)
            }
            UiRequest::SavePdf {
                path,
                dialog,
                append,
                source,
                first_page,
                pages,
            } => {
                let c = PrintChoice {
                    first_page: first_page.to_string(),
                    pages: *pages,
                    ..PrintChoice::of_pdf_source(*source)
                };
                Some(self.save_pdf_as(ctx, path.as_deref(), *dialog, *append, &c))
            }
            UiRequest::SaveExcel {
                path,
                dialog,
                current,
                excel,
            } => {
                let Some(bytes) = self.excel_bytes(*current, excel.clone()) else {
                    return Some(Answer::Error(script::error::UNAVAILABLE));
                };
                Some(self.write_output(ctx, path.as_deref(), *dialog, "xlsx", bytes))
            }
            UiRequest::ExportField { path, text } => {
                let bytes = text.replace('\r', "\r\n").into_bytes();
                Some(self.write_output(ctx, path.as_deref(), path.is_none(), "txt", bytes))
            }
            // A stored path is used with no dialog.
            UiRequest::SaveCopy { path, kind } => {
                if !std::mem::replace(&mut self.steps_ui.saving, true) {
                    let kind = fmstore::copies::CopyKind::from_param(*kind)
                        .unwrap_or(fmstore::copies::CopyKind::Copy);
                    self.steps_ui.saved = None;
                    self.save_to(ctx, true, path.as_ref().map(Into::into), kind, true);
                }
                let code = self.steps_ui.saved.take();
                // The open record's alert is still to be answered.
                if code.is_none() && self.asking() {
                    return None;
                }
                self.steps_ui.saving = false;
                Some(match code {
                    Some(0) => Answer::Continue,
                    Some(e) => Answer::Error(e),
                    None => Answer::Cancel,
                })
            }
            // An XML or ODBC source: its dialog, filled with the step's
            // stored source.
            UiRequest::Import {
                source: script::io::XML,
                stored,
                ..
            } if !cfg!(target_arch = "wasm32") => {
                self.open_xml_import(match stored {
                    Some(script::io::ImportSource::Xml { xml, xsl }) => {
                        Some((xml.clone(), xsl.clone()))
                    }
                    _ => None,
                });
                Some(Answer::Continue)
            }
            UiRequest::Import {
                source: script::io::ODBC,
                stored,
                ..
            } if engine::odbc::AVAILABLE => {
                self.open_odbc_import(match stored {
                    Some(script::io::ImportSource::Odbc {
                        dsn,
                        user,
                        password,
                        sql,
                    }) => Some((dsn.clone(), user.clone(), password.0.clone(), sql.clone())),
                    _ => None,
                });
                Some(Answer::Continue)
            }
            UiRequest::Import { .. } => {
                self.pick_import_file(ctx);
                Some(Answer::Continue)
            }
            UiRequest::Export { .. } => {
                self.open_export();
                Some(Answer::Continue)
            }
            UiRequest::NewFile => self.after_run(After::New),
            UiRequest::OpenFile => self.after_run(After::Open),
            UiRequest::CloseFile => self.after_run(After::Close),
            // SCH-05 v1.2 X10: the file's window opens in front; the script
            // goes on in this file's window.
            UiRequest::ShowFile { path } => {
                #[cfg(not(target_arch = "wasm32"))]
                if !self.others.iter().chain([&*self]).any(|a| a.is_file(path)) {
                    let mut a = App::default();
                    a.load_path(path);
                    // SCH-05 v1.4: in front of every file's windows.
                    a.win.z = script::stack_stamp();
                    self.others.push(a);
                }
                #[cfg(target_arch = "wasm32")]
                let _ = path;
                Some(Answer::Continue)
            }
            UiRequest::ConfirmFile { path } => self.confirm_file(ctx, path),
            UiRequest::ClosePopover => {
                self.objs.popover = None;
                Some(Answer::Continue)
            }
            // Insert from URL: the window stays live while the request
            // runs on its thread; the script goes on once it has answered.
            UiRequest::Fetch { .. } => {
                if self.engine.as_ref().is_none_or(|e| e.fetch_done()) {
                    return Some(Answer::Continue);
                }
                ctx.request_repaint_after(std::time::Duration::from_millis(30));
                None
            }
            // Print PDF and Close PDF without a path: saved where the user
            // says (BaseCraft prints to PDF).
            UiRequest::PdfDocument { path, data, .. } => {
                Some(self.write_output(ctx, path.as_deref(), true, "pdf", data.clone()))
            }
            UiRequest::Arrange(how) => {
                self.arrange_windows(ctx, *how);
                Some(Answer::Continue)
            }
            // Done when the window is next drawn (`App::window_ui`).
            UiRequest::Scroll(op) => {
                self.wins.scroll.push((self.front_name(), *op));
                ctx.request_repaint();
                Some(Answer::Continue)
            }
            UiRequest::Adjust(a) if ctx.embed_viewports() => {
                // The page stays as it is; a window drawn in it follows.
                self.wins.adjust = Some((self.front_name(), *a));
                Some(Answer::Continue)
            }
            UiRequest::Adjust(a) => {
                let cmd = match a {
                    Adjust::Maximize => egui::ViewportCommand::Maximized(true),
                    Adjust::Minimize | Adjust::Hide => egui::ViewportCommand::Minimized(true),
                    Adjust::Restore | Adjust::ResizeToFit => {
                        egui::ViewportCommand::Maximized(false)
                    }
                };
                ctx.send_viewport_cmd(cmd);
                Some(Answer::Continue)
            }
        }
    }

    /// The Open Menu Item and Spelling steps (SCR-20, SCR-12): what their
    /// menu command opens.
    /// Whether the dialog a step opened is still open, for the dialogs a
    /// script waits on (SCR-25 v1.1 §2.9; Manage Layouts does not pause).
    /// Closing one, OK or Annuler, goes on with error 0.
    fn step_dialog_open(&self, ctx: &egui::Context, d: script::AppDialog) -> bool {
        use script::AppDialog as D;
        match d {
            D::ManageDatabase => self.manage_db.is_some(),
            D::ManageValueLists => crate::value_lists_ui::is_open(ctx),
            D::ManageDataSources => crate::sources_ui::is_open(ctx),
            D::ManageContainers => self.containers.is_some(),
            _ => false,
        }
    }

    fn open_step_dialog(&mut self, ctx: &egui::Context, d: script::AppDialog) {
        use crate::launch::Tab;
        use crate::spelling_ui::Scope;
        use script::AppDialog as D;
        match d {
            D::ManageDatabase => self.open_manage_database(),
            D::ManageValueLists => self.open_value_lists(ctx),
            D::FileOptions => self.open_file_options(),
            D::ManageDataSources => self.open_data_sources(ctx),
            D::ManageLayouts => self.open_manage_layouts(ctx),
            D::ManageContainers => self.open_containers(),
            D::ManageThemes => self.open_manage_themes(),
            D::Favorites | D::StarterSolution => {
                let tab = if d == D::Favorites {
                    Tab::Favorites
                } else {
                    Tab::Create
                };
                self.launch.tab = Some(tab);
                self.launch.open = self.doc.is_some();
            }
            D::SelectDictionaries => self.open_dictionaries(),
            D::UserDictionary => self.open_user_dictionary(),
            D::SpellingOptions => self.open_spelling_options(),
            D::CorrectWord => self.open_spelling(Scope::Word),
            D::CheckRecord => self.open_spelling(Scope::Record),
            D::CheckFoundSet => self.open_spelling(Scope::FoundSet),
            D::CheckSelection {
                table,
                record,
                field,
                start,
                len,
            } => self.open_spelling_range(table, record, field, start..start + len),
            D::ScriptWorkspace | D::Preferences | D::FindReplace | D::EditSavedFinds => {}
        }
    }

    fn after_run(&mut self, a: After) -> Option<Answer> {
        self.steps_ui.after = Some(a);
        Some(Answer::Continue)
    }

    /// New / Open / Close File once the script has ended. A new file opens
    /// beside this one, as one opened from the menus does.
    pub fn script_ui_frame(&mut self, ctx: &egui::Context) {
        if self.active.is_some() {
            return;
        }
        match self.steps_ui.after.take() {
            Some(After::Open) => self.open_dialog(ctx),
            Some(After::Close) => {
                *self = App {
                    incoming: self.incoming.clone(),
                    ..Default::default()
                };
            }
            Some(After::New) => match crate::prefs::new_file("Table 1") {
                Ok(b) => self.open_more("Untitled".into(), b),
                Err(e) => self.error = Some(e),
            },
            None => {}
        }
    }

    /// Open URL: FileMaker hands the URL to the OS; BaseCraft asks first.
    fn confirm_url(&mut self, ctx: &egui::Context, url: &str) -> Option<Answer> {
        let lower = url.trim().to_lowercase();
        if !SCHEMES.iter().any(|s| lower.starts_with(s)) {
            return Some(Answer::Cancel);
        }
        let mut answer = None;
        // VIS-74: FileMaker's « Options « Ouvrir URL » », a 366 × 99 px
        // WPF dialog; the URL shown in its box (edits are not kept).
        let title = t("“Open URL” Options");
        let shut = crate::wpf::dialog(ctx, "open_url", title, [366.0, 99.0], |ui| {
            use crate::wpf::{self, at};
            let o = wpf::origin(ui);
            crate::chrome::region(ui, at(o, [11.0, 35.0, 343.0, 52.0]), "URL");
            wpf::group(ui, o, [11.0, 35.0, 343.0, 52.0], "URL", wpf::BG);
            let mut shown = url.to_string();
            wpf::text_box(
                ui,
                at(o, [23.0, 53.0, 318.0, 22.0]),
                &mut shown,
                "URL",
                true,
            );
            if wpf::button(ui, at(o, [214.0, 97.0, 66.0, 22.0]), t("OK"), true, true).clicked() {
                answer = Some(true);
            }
            let r = at(o, [290.0, 97.0, 66.0, 22.0]);
            if wpf::button(ui, r, t("Cancel"), true, false).clicked() {
                answer = Some(false);
            }
        });
        if shut {
            answer = Some(false);
        }
        let yes = answer?;
        if yes {
            if !open_url(url.trim()) {
                self.error = Some(url_refused());
                return Some(Answer::Cancel);
            }
            self.steps_ui.opened = Some(url.trim().to_string());
        }
        Some(if yes {
            Answer::Continue
        } else {
            Answer::Cancel
        })
    }

    /// A data file step writes outside the file's folder: ask first.
    fn confirm_file(&mut self, ctx: &egui::Context, path: &str) -> Option<Answer> {
        let mut answer = None;
        egui::Modal::new(egui::Id::NULL.with("confirm_file")).show(ctx, |ui| {
            ui.set_max_width(480.0);
            ui.heading(t("Write a file"));
            ui.label(t("A script wants to write outside the file's folder:"));
            ui.monospace(path);
            ui.horizontal(|ui| {
                if ui.button(t("Allow")).clicked() {
                    answer = Some(Answer::Continue);
                }
                if ui.button(t("Cancel")).clicked() {
                    answer = Some(Answer::Cancel);
                }
            });
        });
        answer
    }

    fn pick_index(&mut self, ctx: &egui::Context, values: &[String]) -> Option<Answer> {
        let mut answer = None;
        egui::Modal::new(egui::Id::NULL.with("insert_index")).show(ctx, |ui| {
            ui.heading(t("Insert from Index"));
            egui::ScrollArea::vertical()
                .max_height(260.0)
                .show(ui, |ui| {
                    for (i, v) in values.iter().enumerate() {
                        let r = ui.selectable_label(self.steps_ui.pick == Some(i), v);
                        if r.clicked() {
                            self.steps_ui.pick = Some(i);
                        }
                        if r.double_clicked() {
                            answer = Some(true);
                        }
                    }
                });
            ui.horizontal(|ui| {
                if ui.button(t("OK")).clicked() {
                    answer = Some(true);
                }
                if ui.button(t("Cancel")).clicked() {
                    answer = Some(false);
                }
            });
        });
        let ok = answer?;
        let pick = self.steps_ui.pick.take();
        Some(match pick.and_then(|i| values.get(i)) {
            Some(v) if ok => Answer::Text(v.clone()),
            _ => Answer::Cancel,
        })
    }

    /// The current layout as PDF (Print, Save Records as PDF), appended to
    /// the PDF `existing` when given, for the Print dialog's or the step's
    /// choice (PRN-01 v1.9 §2.8, PRN-02 v1.4 §2.1a): the found set, the
    /// current record, or one blank record; the first page numbered as
    /// asked.
    ///
    /// FileMaker 26: the Print and PDF steps of a full-access script write
    /// a layout the account has no access to as it is, while the window
    /// goes on showing « <No Access> »: the layout itself takes the place of
    /// [`App::no_access`]'s for as long as the step's PDF is made.
    pub(crate) fn pdf_bytes_as(
        &mut self,
        existing: Option<&[u8]>,
        c: &PrintChoice,
    ) -> Option<Vec<u8>> {
        let hidden = self.no_access() && self.is_elevated();
        let i = self.layout;
        let d = self.doc.as_mut()?;
        let own = d.layouts.get(i).map(|l| l.id);
        let real = d.db.layouts.iter().find(|l| hidden && Some(l.id) == own);
        let Some(real) = real.cloned() else {
            return self.layout_pdf(existing, c);
        };
        let shown = std::mem::replace(&mut d.layouts[i], real);
        let out = self.layout_pdf(existing, c);
        if let Some(d) = self.doc.as_mut() {
            d.layouts[i] = shown;
        }
        out
    }

    fn layout_pdf(&mut self, existing: Option<&[u8]>, c: &PrintChoice) -> Option<Vec<u8>> {
        let (o, t) = (self.occ()?, self.table()?);
        let mut found = match c.records {
            PrintRecords::Found => self.found(o).clone(),
            PrintRecords::Current => self.current_record().into_iter().collect(),
            PrintRecords::Blank => Vec::new(),
        };
        let appearance = match c.records {
            PrintRecords::Blank => match c.blank_style {
                1 => print::Appearance::Boxes,
                2 => print::Appearance::Underlines,
                3 => print::Appearance::Placeholder,
                _ => print::Appearance::AsFormatted,
            },
            _ => print::Appearance::AsFormatted,
        };
        let d = self.doc.as_ref()?;
        let references = crate::container::references(d);
        let l = d.layouts.get(self.layout)?;
        let table = (self.view == crate::View::Table).then(|| self.table_on_paper(t, l));
        let opts = print::PrintOptions {
            first_page: c.first_page.trim().parse().unwrap_or(1),
            appearance,
            blank: c.records == PrintRecords::Blank,
            pages: c.pages,
            references: Some(&references),
            tr,
            table: table.as_ref(),
        };
        let blank;
        let db = if c.records == PrintRecords::Blank {
            // A copy with one empty record (no auto-enter): the file's
            // records are left alone.
            let (db, r) = d.db.with_blank_record(t)?;
            found = vec![r];
            blank = db;
            &blank
        } else {
            &d.db
        };
        match print::pdf_from(
            db,
            &print::Charts::new(),
            l.id,
            &found,
            self.current_sort(),
            &crate::preview::pdf_paper(c.setup.unwrap_or(d.page_setup), l),
            existing,
            &opts,
        ) {
            Ok((b, _)) => Some(b),
            Err(e) => {
                self.error = Some(e);
                None
            }
        }
    }

    /// Save Records as PDF; `append`: after the pages of the PDF already
    /// at `path` (a new file when there is none).
    fn save_pdf(&mut self, ctx: &egui::Context, path: Option<&str>, dialog: bool, append: bool) {
        self.save_pdf_as(ctx, path, dialog, append, &PrintChoice::default());
    }

    /// [`Self::save_pdf`] of the records and appearance `c`. A PDF pages
    /// cannot be added to is left as it is: SCR-23 §2.5's error 830.
    pub(crate) fn save_pdf_as(
        &mut self,
        ctx: &egui::Context,
        path: Option<&str>,
        dialog: bool,
        append: bool,
        c: &PrintChoice,
    ) -> Answer {
        #[cfg(not(target_arch = "wasm32"))]
        let existing = match path.filter(|_| append).map(std::fs::read) {
            None => None,
            Some(Ok(b)) if fmstore::pdf::appendable(&b).is_some() => Some(b),
            Some(Err(e)) if e.kind() == std::io::ErrorKind::NotFound => None,
            Some(r) => {
                self.error = Some(match r {
                    Ok(_) => t("The pages cannot be added to this PDF: it is protected, damaged or of a kind BaseCraft cannot add to. It was not changed.").into(),
                    Err(e) => e.to_string(),
                });
                return Answer::Error(u32::from(fmstore::pdfsteps::NOT_A_PDF));
            }
        };
        #[cfg(target_arch = "wasm32")]
        let existing: Option<Vec<u8>> = {
            let _ = append;
            None
        };
        match self.pdf_bytes_as(existing.as_deref(), c) {
            Some(b) => self.write_output(ctx, path, dialog, "pdf", b),
            None => Answer::Error(script::error::UNAVAILABLE),
        }
    }

    /// Print (the step and File > Print...): the found set as PDF, handed
    /// to the OS. With dialog, the PDF opens in the system viewer, whose
    /// Print dialog takes over; without, it goes to the default printer
    /// (`print_file`). In the browser it is downloaded.
    pub(crate) fn print(&mut self, ctx: &egui::Context, dialog: bool) {
        self.print_as(ctx, dialog, &PrintChoice::default());
    }

    /// [`Self::print`] with the Print dialog's choice.
    fn print_as(&mut self, ctx: &egui::Context, dialog: bool, c: &PrintChoice) {
        if self.doc.as_ref().is_some_and(|d| !d.db.can_print()) {
            self.error = Some(engine::DENIED_MESSAGE.into());
            return;
        }
        let Some(bytes) = self.pdf_bytes_as(None, c) else {
            return;
        };
        #[cfg(target_arch = "wasm32")]
        {
            let _ = dialog;
            self.write_output(ctx, None, true, "pdf", bytes);
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let _ = ctx;
            // Our own name in the temporary folder: nothing of the user's
            // goes on a command line.
            let dir = std::env::temp_dir();
            clear_old_prints(&dir);
            let path = match write_print(&dir, &bytes) {
                Ok(path) => path,
                Err(e) => {
                    self.error = Some(e.to_string());
                    return;
                }
            };
            if let Err(e) = print_file(&path, dialog) {
                self.error = Some(e);
            }
            self.steps_ui.printed = Some((path, dialog));
        }
    }

    /// File › Print…: FileMaker's own controls (PRN-01 v1.9 §2.8), then on
    /// OK the PDF goes to the system viewer, whose Print dialog has the
    /// printer, the range and the copies.
    pub(crate) fn print_dialog(&mut self, ctx: &egui::Context) {
        let Some(c) = self.steps_ui.print_dialog.as_mut() else {
            return;
        };
        let mut close = None;
        let shut = crate::wpf::dialog(ctx, "print", l("Imprimer", "Print"), [430.0, 180.0], |ui| {
            use crate::wpf::{self, INK, at};
            // Client coordinates (the title bar is above them).
            let o = ui.max_rect().min;
            wpf::text(ui, o, 16.0, 20.0, l("Imprimer :", "Print:"), INK);
            let choices = [
                (
                    PrintRecords::Found,
                    l(
                        "Enregistrements en cours d'utilisation",
                        "Records being browsed",
                    ),
                ),
                (
                    PrintRecords::Current,
                    l("Enregistrement courant", "Current record"),
                ),
                (
                    PrintRecords::Blank,
                    l(
                        "Enregistrements vierges avec rubriques",
                        "Blank record, showing fields",
                    ),
                ),
            ];
            let items: Vec<_> = choices
                .iter()
                .map(|(k, s)| (*k, *s, *k == c.records))
                .collect();
            let shown = choices
                .iter()
                .find(|x| x.0 == c.records)
                .map_or("", |x| x.1);
            let r = at(o, [150.0, 16.0, 264.0, 22.0]);
            if let Some(v) = wpf::combo(ui, r, "print_records", shown, true, &items) {
                c.records = v;
            }
            if c.records == PrintRecords::Blank {
                let fr = crate::i18n::french();
                let name = |i: usize| {
                    if fr {
                        BLANK_STYLES[i].0
                    } else {
                        BLANK_STYLES[i].1
                    }
                };
                let items: Vec<_> = (0..4).map(|i| (i, name(i), i == c.blank_style)).collect();
                let r = at(o, [150.0, 46.0, 264.0, 22.0]);
                let shown = name(c.blank_style.min(3));
                if let Some(v) = wpf::combo(ui, r, "print_blank", shown, true, &items) {
                    c.blank_style = v;
                }
            }
            let caption = l("Numéroter les pages à partir de :", "Number pages from:");
            wpf::text(ui, o, 16.0, 84.0, caption, INK);
            wpf::text_box(
                ui,
                at(o, [230.0, 81.0, 60.0, 21.0]),
                &mut c.first_page,
                caption,
                true,
            );
            let note = l(
                "L'imprimante, l'étendue et les copies : dans la boîte Imprimer du système.",
                "Printer, range and copies: in the system's Print dialog.",
            );
            wpf::text(ui, o, 16.0, 116.0, note, wpf::INK_OFF);
            if wpf::button(ui, at(o, [254.0, 146.0, 75.0, 22.0]), "OK", true, true).clicked() {
                close = Some(true);
            }
            let r = at(o, [339.0, 146.0, 75.0, 22.0]);
            if wpf::button(ui, r, l("Annuler", "Cancel"), true, false).clicked() {
                close = Some(false);
            }
        });
        if shut {
            close = Some(false);
        }
        let Some(ok) = close else { return };
        let c = self.steps_ui.print_dialog.take();
        if let Some(c) = c.filter(|_| ok) {
            self.print_as(ctx, true, &c);
        }
    }

    /// File › Print Setup…: opens the dialog on the file's setup.
    pub(crate) fn open_page_setup(&mut self) {
        let file = self.doc.as_ref().map(|d| d.page_setup);
        self.steps_ui.page_setup = Some(file.unwrap_or_else(print::PageSetup::usual));
    }

    /// The file's paper and orientation, written into it when they change
    /// (PRN-01 v1.12 §2.8.1). A hosted or read-only file, or an account
    /// without full access (🔸 as File Options), keeps them for the session.
    fn set_page_setup(&mut self, c: print::PageSetup) {
        let hosted = self.hosted();
        let Some(d) = self.doc.as_mut().filter(|d| d.page_setup != c) else {
            return;
        };
        d.page_setup = c;
        if hosted || d.db.access.read_only || !d.db.full_access() {
            return;
        }
        let (w, h) = c.upright();
        let mut b = d.file.bytes().to_vec();
        let lay = fmstore::update::Layout::default();
        let size = (w as f32, h as f32);
        let r = fmstore::file_options::write_page_setup(&mut b, size, c.landscape, lay)
            .map_err(|e| e.to_string())
            .and_then(|()| d.file.replaced(b).map_err(|e| e.to_string()));
        match r {
            Ok(f) => {
                d.file = f;
                self.dirty = true;
            }
            Err(e) => self.error = Some(e),
        }
    }

    /// File › Print Setup… (PRN-01 v1.9 §2.8): *Papier* (*Taille*,
    /// *Source*) and *Orientation*; OK sets the file's paper, which
    /// Preview, Print and Save Records as PDF use. The system dialog's
    /// *Imprimante* part is left out: BaseCraft names no printer.
    pub(crate) fn page_setup_dialog(&mut self, ctx: &egui::Context) {
        let Some(c) = self.steps_ui.page_setup.as_mut() else {
            return;
        };
        let mut close = None;
        let title = l("Configuration de l'impression", "Print Setup");
        // VIS-101: the Win32 dialog, 432 × 289 px, in « MS Shell Dlg »
        // 11 px. Its *Imprimante* part shows no printer: BaseCraft names
        // none (its values stay blank, *Propriétés...* and *Réseau...*
        // greyed).
        let shut = crate::wpf::dialog(ctx, "page_setup", title, [432.0, 289.0], |ui| {
            use crate::wpf::{self, INK, at};
            wpf::set_face(ui.ctx(), "MS Shell Dlg", "Microsoft Sans Serif", 11.0);
            let o = wpf::origin(ui);
            let fr = crate::i18n::french();
            let label = |ui: &egui::Ui, r: [f32; 4], s: &str| {
                wpf::text_in(ui, at(o, r), s, s, INK);
            };
            let group = |ui: &egui::Ui, r: [f32; 4], s: &str| {
                wpf::region(ui, at(o, r), s);
                wpf::group(ui, o, r, s, wpf::BG);
            };
            group(ui, [13.0, 38.0, 408.0, 137.0], l("Imprimante", "Printer"));
            let none: [(u8, &str, bool); 0] = [];
            wpf::combo(
                ui,
                at(o, [79.0, 60.0, 228.0, 21.0]),
                "page_printer",
                "",
                false,
                &none,
            );
            let r = at(o, [319.0, 59.0, 90.0, 23.0]);
            wpf::button(ui, r, l("Propriétés...", "Properties..."), false, false);
            label(ui, [22.0, 64.0, 54.0, 13.0], l("Nom :", "Name:"));
            label(ui, [22.0, 90.0, 54.0, 16.0], l("État :", "Status:"));
            label(ui, [22.0, 109.0, 54.0, 16.0], l("Type :", "Type:"));
            label(ui, [22.0, 129.0, 71.0, 16.0], l("Emplacement :", "Where:"));
            label(
                ui,
                [22.0, 148.0, 69.0, 16.0],
                l("Commentaire :", "Comment:"),
            );
            group(ui, [13.0, 181.0, 246.0, 91.0], l("Papier", "Paper"));
            label(ui, [22.0, 207.0, 54.0, 13.0], l("Taille :", "Size:"));
            // A step's own paper is shown, the list alone can be chosen.
            let shown = c.name(fr);
            let items: Vec<_> = (0..)
                .zip(&print::PAPER_SIZES)
                .map(|(i, p)| {
                    let on = c.custom.is_none() && i == c.size;
                    (i, if fr { p.0 } else { p.1 }, on)
                })
                .collect();
            let r = at(o, [79.0, 203.0, 168.0, 21.0]);
            if let Some(v) = wpf::combo(ui, r, "page_size", &shown, true, &items) {
                (c.size, c.custom) = (v, None);
            }
            label(ui, [22.0, 239.0, 54.0, 13.0], l("Source :", "Source:"));
            // ponytail: the sources are the printer's; one fixed entry.
            let auto = l("Sélection automatique", "Automatically Select");
            let r = at(o, [79.0, 236.0, 168.0, 21.0]);
            wpf::combo(ui, r, "page_source", auto, false, &[(0, auto, true)]);
            group(ui, [271.0, 181.0, 150.0, 91.0], "Orientation");
            // The page, upright or lying, in its 27 × 33 px square.
            let sq = at(o, [286.0, 213.0, 27.0, 33.0]);
            let page = if c.landscape {
                egui::Rect::from_center_size(sq.center(), egui::vec2(27.0, 21.0))
            } else {
                egui::Rect::from_center_size(sq.center(), egui::vec2(21.0, 27.0))
            };
            ui.painter().rect_filled(page, 0.0, egui::Color32::WHITE);
            ui.painter().rect_stroke(
                page,
                0.0,
                egui::Stroke::new(1.0, INK),
                egui::StrokeKind::Inside,
            );
            if wpf::radio_in(
                ui,
                at(o, [337.0, 203.0, 78.0, 20.0]),
                "Portrait",
                !c.landscape,
                true,
            ) {
                c.landscape = false;
            }
            let r = at(o, [337.0, 236.0, 78.0, 20.0]);
            if wpf::radio_in(ui, r, l("Paysage", "Landscape"), c.landscape, true) {
                c.landscape = true;
            }
            wpf::button(
                ui,
                at(o, [12.0, 285.0, 72.0, 23.0]),
                l("Réseau...", "Network..."),
                false,
                false,
            );
            if wpf::button(ui, at(o, [271.0, 285.0, 72.0, 23.0]), "OK", true, true).clicked() {
                close = Some(true);
            }
            let r = at(o, [349.0, 285.0, 72.0, 23.0]);
            if wpf::button(ui, r, l("Annuler", "Cancel"), true, false).clicked() {
                close = Some(false);
            }
            wpf::plain_face(ui.ctx());
        });
        if shut {
            close = Some(false);
        }
        let Some(ok) = close else { return };
        let c = self.steps_ui.page_setup.take();
        if let Some(c) = c.filter(|_| ok) {
            self.set_page_setup(c);
        }
        self.steps_ui.setup_done = Some(ok);
    }

    /// File › Save/Send Records As › Excel… or PDF…: asks where.
    pub(crate) fn save_records_as(&mut self, ctx: &egui::Context, excel: bool) {
        // The set's « Autoriser l'exportation », and for a PDF 🔸 « Autoriser
        // l'impression » (as the CLI's print-pdf); the steps check theirs.
        if self.doc.as_ref().is_some_and(|d| match excel {
            true => !d.db.can_export(),
            false => !d.db.can_print(),
        }) {
            return self.deny();
        }
        if !excel {
            self.save_pdf(ctx, None, true, false);
            return;
        }
        #[cfg(not(target_arch = "wasm32"))]
        let path = {
            let name = self.doc.as_ref().map_or("Untitled", |d| d.name.as_str());
            let title = l(
                "Sauvegarder les enregistrements sous forme de fichier Excel",
                "Save Records as Excel",
            );
            let d = rfd::FileDialog::new()
                .set_title(title)
                .add_filter("xlsx", &["xlsx"])
                .set_file_name(format!("{name}.xlsx"));
            let Some(p) = crate::launch::save_file(d) else {
                return;
            };
            p
        };
        #[cfg(target_arch = "wasm32")]
        let path = Default::default();
        self.ask_excel(None, path);
    }

    /// Save Records as Excel (IO-02 §2.5): the layout's field objects by
    /// position, top to bottom then left to right (§2.5.1; 🔸 those in a
    /// portal too, as v1.5 §2.5.2 found: v1.3's layout `P` had one placed
    /// lower), and the found set in order, or the `current` record.
    pub(crate) fn excel_bytes(
        &mut self,
        current: bool,
        x: engine::export::Excel,
    ) -> Option<Vec<u8>> {
        let (o, t) = (self.occ()?, self.table()?);
        let mut listed = self.found(o).to_vec();
        let mut found = match current {
            true => vec![self.current_record()?],
            false => listed.clone(),
        };
        let d = self.doc.as_ref()?;
        // FileMaker 26: hidden records are left out; a denied field keeps
        // its column, empty, under « <No Access> ».
        d.db.retain_viewable(t, &mut found);
        d.db.retain_viewable(t, &mut listed);
        let l = d.layouts.get(self.layout)?;
        let to = (l.table_occurrence & 0xFFF) as u32;
        let mut columns: Vec<engine::export::Column> = Vec::new();
        let mut portals = Vec::new();
        // On the page: a field in a group or a panel has bounds of its own.
        let fields = l.objects.iter().filter(|o| o.kind == 1);
        let mut objects: Vec<_> = fields.map(|o| (l.absolute(o), o)).collect();
        objects.sort_by(|(a, _), (b, _)| a.top.total_cmp(&b.top).then(a.left.total_cmp(&b.left)));
        for (_, o) in objects {
            let Some((fto, f, _)) = o.field else { continue };
            let fto = (fto & 0xFFF) as u32;
            let Some(tbl) = d.db.table_of(fto) else {
                continue;
            };
            let Some(fd) = tbl.field(f as u32) else {
                continue;
            };
            portals.push(portal_of(l, o));
            columns.push(engine::export::Column {
                to: fto,
                table: tbl.id,
                field: fd.id,
                name: match d.db.field_access(tbl.id, fd.id) {
                    fmp12::security::NO_ACCESS => tr(engine::NO_ACCESS_TEXT).into(),
                    _ if fto == to => fd.name.clone(),
                    _ => {
                        let o = d.db.occurrences.iter().find(|o| o.id == fto);
                        format!("{}::{}", o.map_or("", |o| o.name.as_str()), fd.name)
                    }
                },
                data_type: fd.data_type,
            });
        }
        let file_name = format!("{}.fmp12", d.name);

        let out = engine::export::Export {
            db: &d.db,
            to,
            found: &found,
            columns: &columns,
            formatted: true,
            file_name: &file_name,
            group_by: &[],
            charset: Default::default(),
            layout: None,
        };
        Some(out.layout_xlsx(&x, &portals, &listed))
    }

    /// Writes a script's output file: at `path` (`Host::file_target`'s)
    /// with no dialog; otherwise a save dialog (a download in the browser)
    /// asks where. Cancelled or not written: the step's error.
    fn write_output(
        &mut self,
        ctx: &egui::Context,
        path: Option<&str>,
        dialog: bool,
        ext: &str,
        bytes: Vec<u8>,
    ) -> Answer {
        let name = self
            .doc
            .as_ref()
            .map_or("Untitled".into(), |d| d.name.clone());
        #[cfg(not(target_arch = "wasm32"))]
        if !dialog && let Some(p) = path {
            return match fmstore::session::write_atomic(p.as_ref(), &bytes) {
                Ok(()) => Answer::Continue,
                Err(e) => {
                    self.error = Some(e.to_string());
                    Answer::Error(script::files::FILE_WRITE)
                }
            };
        }
        let _ = (path, dialog);
        let mut error = None;
        let saved =
            crate::records::save_bytes(ctx, format!("{name}.{ext}"), ext, bytes, &mut error);
        match (saved, error) {
            (true, _) => Answer::Continue,
            (false, None) => Answer::Cancel,
            (false, e) => {
                self.error = e;
                Answer::Error(script::files::FILE_WRITE)
            }
        }
    }
}

/// The portal of `l` that `o` is in, directly or in a group.
fn portal_of<'a>(
    l: &'a fmp12::layouts::Layout,
    o: &fmp12::layouts::LayoutObject,
) -> Option<&'a fmp12::layouts::LayoutObject> {
    let mut up = o.parent;
    // Bounded: a damaged file may loop.
    for _ in 0..l.objects.len() {
        let p = up.and_then(|id| l.objects.iter().find(|x| x.id == id))?;
        if p.portal.is_some() {
            return Some(p);
        }
        up = p.parent;
    }
    None
}

#[cfg(not(target_arch = "wasm32"))]
fn pick_folder(title: &str) -> Answer {
    let mut d = rfd::FileDialog::new();
    if !title.is_empty() {
        d = d.set_title(title);
    }
    match d.pick_folder() {
        // FileMaker paths: `/C:/dir/` on Windows, `/dir/` elsewhere.
        Some(p) => {
            let s = p.to_string_lossy().replace('\\', "/");
            let s = if s.starts_with('/') {
                s
            } else {
                format!("/{s}")
            };
            Answer::Text(if s.ends_with('/') { s } else { format!("{s}/") })
        }
        None => Answer::Cancel,
    }
}

/// No folders in the browser: cancelled (error 1).
#[cfg(target_arch = "wasm32")]
fn pick_folder(_title: &str) -> Answer {
    Answer::Cancel
}

#[cfg(not(target_arch = "wasm32"))]
static PRINT_JOBS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// A new file of `dir` for the viewer to print, for this user only.
#[cfg(not(target_arch = "wasm32"))]
fn write_print(dir: &std::path::Path, bytes: &[u8]) -> std::io::Result<std::path::PathBuf> {
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    loop {
        let n = PRINT_JOBS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let path = dir.join(format!("basecraft-print-{}-{n}.pdf", std::process::id()));
        match o.open(&path) {
            Ok(mut f) => {
                std::io::Write::write_all(&mut f, bytes)?;
                return Ok(path);
            }
            // Of an earlier run that had this number.
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    }
}

/// Removes the printed files of `dir` older than an hour: they hold records
/// in clear. At each print and each start.
// ponytail: nothing tells when the viewer is done with one, so the last
// ones stay until then.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn clear_old_prints(dir: &std::path::Path) {
    let old = std::time::Duration::from_secs(3600);
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = e.file_name();
        let name = name.to_string_lossy();
        let aged = || e.metadata().ok()?.modified().ok()?.elapsed().ok();
        if name.starts_with("basecraft-print-")
            && name.ends_with(".pdf")
            && aged().is_some_and(|a| a > old)
        {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

/// Hands a PDF to the OS, with no shell parsing a user's text (the path
/// is BaseCraft's own temporary file, passed as one argument or, to
/// PowerShell, in an environment variable):
///
/// * with dialog: the system viewer (`rundll32 url.dll,FileProtocolHandler`
///   on Windows, `open` on macOS, `xdg-open` elsewhere), whose Print
///   dialog the user prints from;
/// * without: the default printer, by the PDF handler's "print" verb on
///   Windows (`powershell Start-Process -Verb Print`), by CUPS `lp`
///   elsewhere; when that fails the PDF opens in the viewer instead.
///
/// Tests never reach the OS.
#[cfg(not(target_arch = "wasm32"))]
fn print_file(path: &std::path::Path, dialog: bool) -> Result<(), String> {
    #[cfg(test)]
    {
        let _ = (path, dialog);
        Ok(())
    }
    #[cfg(not(test))]
    {
        use std::process::Command;
        if !dialog {
            #[cfg(target_os = "windows")]
            use std::os::windows::process::CommandExt;
            #[cfg(target_os = "windows")]
            let r = Command::new("powershell")
                .creation_flags(0x0800_0000) // CREATE_NO_WINDOW: no console flashes
                .args([
                    "-NoProfile",
                    "-NonInteractive",
                    "-Command",
                    "Start-Process -FilePath $env:BASECRAFT_PRINT -Verb Print",
                ])
                .env("BASECRAFT_PRINT", path)
                .status();
            #[cfg(not(target_os = "windows"))]
            let r = Command::new("lp").arg(path).status();
            if r.is_ok_and(|s| s.success()) {
                return Ok(());
            }
        }
        let s = path.to_string_lossy();
        #[cfg(target_os = "windows")]
        let r = Command::new("rundll32")
            .args(["url.dll,FileProtocolHandler", &s])
            .spawn();
        #[cfg(target_os = "macos")]
        let r = Command::new("open").arg(&*s).spawn();
        #[cfg(all(unix, not(target_os = "macos")))]
        let r = Command::new("xdg-open").arg(&*s).spawn();
        r.map(|_| ()).map_err(|e| e.to_string())
    }
}

/// Opens a file with the OS, as a `file:` URL.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn open_file(path: &std::path::Path) {
    let p = path.to_string_lossy().replace('\\', "/");
    open_url(&format!("file:///{}", p.trim_start_matches('/')));
}

/// The longest URL handed over: it is an argument of a command, and
/// Windows' command lines end at 32,767 characters.
pub(crate) const MAX_URL: usize = 32_000;

/// What is said of a URL [`open_url`] could not hand over.
pub(crate) fn url_refused() -> String {
    l(
        "Cette adresse ou ce courrier n'a pas pu être ouvert : il est peut-être trop long.",
        "This address or email could not be opened: it may be too long.",
    )
    .into()
}

/// Hands a URL to the OS (no shell: the URL is one argument); whether it
/// could be.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn open_url(url: &str) -> bool {
    if url.len() > MAX_URL {
        return false;
    }
    #[cfg(test)]
    return true;
    #[cfg(all(not(test), target_os = "windows"))]
    return std::process::Command::new("rundll32")
        .args(["url.dll,FileProtocolHandler", url])
        .spawn()
        .is_ok();
    #[cfg(all(not(test), target_os = "macos"))]
    return std::process::Command::new("open").arg(url).spawn().is_ok();
    #[cfg(all(not(test), unix, not(target_os = "macos")))]
    return std::process::Command::new("xdg-open")
        .arg(url)
        .spawn()
        .is_ok();
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn open_url(url: &str) -> bool {
    web_sys::window().is_some_and(|w| w.open_with_url_and_target(url, "_blank").is_ok())
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod print_file_tests {
    /// The printed PDFs hold records in clear: those older than an hour
    /// go, the new one and other files stay.
    #[test]
    fn old_printed_files_are_removed() {
        let dir = std::env::temp_dir().join(format!("basecraft-prints-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let old = super::write_print(&dir, b"old").unwrap();
        let other = dir.join("report.pdf");
        std::fs::write(&other, b"other").unwrap();
        let hours = std::time::SystemTime::now() - std::time::Duration::from_secs(7200);
        for f in [&old, &other] {
            let f = std::fs::File::options().write(true).open(f).unwrap();
            f.set_modified(hours).unwrap();
        }
        let new = super::write_print(&dir, b"new").unwrap();
        super::clear_old_prints(&dir);
        assert_eq!(
            [&old, &other, &new].map(|f| f.exists()),
            [false, true, true]
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
