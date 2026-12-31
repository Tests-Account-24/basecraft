//! File › Recover… (STO-06 §2.1, `fmstore::recover`): pick the damaged
//! file (with *Check Consistency…*), name the recovered file (default
//! `fmstore::recover::output_name`, in the same folder, or another place
//! chosen in the save dialog), then the advanced options, remembered for
//! the session. Every analysis box off asks for
//! FileMaker's confirmation first. The source is only read; the result
//! alert is FileMaker's (French) text and `Recuperer.log` is appended next
//! to the source. Desktop only: the web build has no folder to write in.

use std::path::{Path, PathBuf};

use eframe::egui;
use fmstore::recover::{self, IndexTiming, Locks, Mode, Options};
use fmstore::runtime::RealFs;
use fmstore::session::{read_path, same_file, write_atomic};

use crate::{App, i18n};

pub fn t(key: &'static str) -> &'static str {
    if !i18n::french() {
        return key;
    }
    match key {
        "Recover…" => "Récupérer…",
        "Select Damaged File" => "Sélectionner un fichier endommagé",
        "Choose…" => "Choisir…",
        "Check Consistency…" => "Contrôler la cohérence...",
        "Select" => "Sélectionner",
        "Open Log File..." => "Ouvrir fichier journal...",
        "Name Recovered File" => "Nommer le fichier récupéré",
        "Recovered file name:" => "Nom du fichier récupéré :",
        "Advanced Recovery Options" => "Options de récupération avancées",
        "Generate new file:" => "Générer un nouveau fichier :",
        "Copy file blocks as-is" => "Copier les blocs de fichier tels quels",
        "Copy logical structure (same as Compacted Copy)" => {
            "Copier la structure logique (identique à Copie compactée)"
        }
        "Scan and rebuild file (omit bad blocks)" => {
            "Analyser les blocs et reconstituer le fichier (omettre les blocs incorrects)"
        }
        "Scan record data; rebuild fields and tables (schema)" => {
            "Analyser les données d'enregistrement et reconstituer les rubriques et les tables (schéma)"
        }
        "Scan and rebuild scripts, layouts, etc. (structure)" => {
            "Analyser et reconstituer les scripts, les modèles, etc. (structure)"
        }
        "Rebuild field indexes" => "Reconstituer les index de rubrique",
        "Now" => "Maintenant",
        "Later (as needed)" => "Plus tard (en fonction des besoins)",
        "Delete cached settings (page setup, sort order, etc.)" => {
            "Supprimer les paramètres mis en cache (mise en page, ordre de tri, etc.)"
        }
        "Bypass startup script and layout (full access required)" => {
            "Contourner le script et le modèle de démarrage (Accès intégral requis)"
        }
        "Recover" => "Récupérer",
        "Cancel" => "Annuler",
        "OK" => "OK",
        "The recovered file must not replace the damaged one." => {
            "Le fichier récupéré ne doit pas remplacer le fichier endommagé."
        }
        "A file with this name already exists. Choose another name." => {
            "Un fichier porte déjà ce nom. Choisissez un autre nom."
        }
        _ => key,
    }
}

enum Step {
    /// The damaged file, once picked.
    Select(Option<PathBuf>),
    /// The consistency check's alert, over the picked file.
    Checked(PathBuf, String),
    /// Source, recovered file name (or whole path, from the save dialog).
    Name(PathBuf, String),
    /// Every analysis box off: FileMaker's confirmation.
    Confirm(PathBuf, String),
}

/// File › Recover…'s dialog; the options and the sources a failed as-is
/// copy locked stay for the session.
#[derive(Default)]
pub struct State {
    step: Option<Step>,
    opts: Option<Options>,
    locks: Locks,
}

impl App {
    pub(crate) fn open_recover(&mut self) {
        self.recovery.step = Some(Step::Select(None));
    }

    pub(crate) fn recover_dialog(&mut self, ctx: &egui::Context) {
        let Some(step) = self.recovery.step.take() else {
            return;
        };
        let mut opts = self.recovery.opts.unwrap_or_default();
        let mut next = Some(step);
        egui::Modal::new(egui::Id::NULL.with("recover")).show(ctx, |ui| {
            ui.set_min_width(520.0);
            next = match next.take() {
                Some(Step::Select(path)) => self.select(ui, path),
                Some(Step::Checked(src, alert)) => {
                    ui.label(i18n::shown(&alert));
                    let key = |k| ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, k));
                    let ok = key(egui::Key::Enter) | key(egui::Key::Escape);
                    ui.horizontal(|ui| {
                        if ui.button(t("Open Log File...")).clicked() {
                            crate::script_ui::open_file(&recover::log_path(&src));
                        }
                        if ok | ui.button(t("OK")).clicked() {
                            Some(Step::Select(Some(src)))
                        } else {
                            Some(Step::Checked(src, alert))
                        }
                    })
                    .inner
                }
                Some(Step::Name(src, name)) => name_step(ui, &mut opts, src, name),
                Some(Step::Confirm(src, name)) => {
                    ui.label(i18n::shown(recover::CONFIRM_NO_ANALYSIS));
                    ui.horizontal(|ui| {
                        if ui.button(t("OK")).clicked() {
                            self.run_recover(&src, &name, &opts);
                            None
                        } else if ui.button(t("Cancel")).clicked() {
                            Some(Step::Name(src.clone(), name.clone()))
                        } else {
                            Some(Step::Confirm(src.clone(), name.clone()))
                        }
                    })
                    .inner
                }
                None => None,
            };
        });
        // OK on the name step: straight to the recovery unless both
        // analysis boxes are off.
        if let Some(Step::Confirm(src, name)) = &next
            && !opts.needs_confirmation()
        {
            self.run_recover(&src.clone(), &name.clone(), &opts);
            next = None;
        }
        self.recovery.opts = Some(opts);
        self.recovery.step = next;
    }

    fn select(&mut self, ui: &mut egui::Ui, mut path: Option<PathBuf>) -> Option<Step> {
        ui.heading(t("Select Damaged File"));
        ui.horizontal(|ui| {
            ui.label(
                path.as_ref()
                    .map_or(String::new(), |p| p.display().to_string()),
            );
            if ui.button(t("Choose…")).clicked()
                && let Some(p) = crate::launch::pick_file(
                    rfd::FileDialog::new().add_filter("FileMaker", &["fmp12"]),
                )
            {
                path = Some(p);
            }
        });
        let mut out = Some(Step::Select(None));
        ui.horizontal(|ui| {
            if ui
                .add_enabled(path.is_some(), egui::Button::new(t("Check Consistency…")))
                .clicked()
                && let Some(p) = &path
            {
                out = self.check_file(p).or(out.take());
            }
            if ui
                .add_enabled(path.is_some(), egui::Button::new(t("Select")))
                .clicked()
                && let Some(p) = &path
            {
                out = Some(Step::Name(p.clone(), recover::output_name(&file_name(p))));
            } else if ui.button(t("Cancel")).clicked() {
                out = None;
            }
        });
        match out {
            Some(Step::Select(_)) => Some(Step::Select(path)),
            other => other,
        }
    }

    fn check_file(&mut self, p: &Path) -> Option<Step> {
        let r = match read_path(p) {
            Ok(b) => recover::check(&b),
            Err(e) => {
                self.messages
                    .push((String::new(), format!("{}: {e}", p.display())));
                return None;
            }
        };
        recover::append_log(&mut RealFs, p, now(), &r.log_lines(false));
        Some(Step::Checked(p.to_path_buf(), r.alert()))
    }

    fn run_recover(&mut self, src: &Path, name: &str, opts: &Options) {
        let out = src.with_file_name(name);
        let title = t("Recover…").to_string();
        // Another case or spelling of the source's name is the source too.
        let refused = if same_file(&out, src) {
            Some("The recovered file must not replace the damaged one.")
        } else if out.exists() {
            Some("A file with this name already exists. Choose another name.")
        } else {
            None
        };
        if let Some(why) = refused {
            self.messages.push((title, t(why).into()));
            return;
        }
        let bytes = match read_path(src) {
            Ok(b) => b,
            Err(e) => {
                self.messages
                    .push((title, format!("{}: {e}", src.display())));
                return;
            }
        };
        let locks = &mut self.recovery.locks;
        let (lines, alert) = match locks.recover(src, &file_name(&out), &bytes, opts) {
            Ok((file, report)) => match write_atomic(&out, &file) {
                Ok(()) => (report.lines.clone(), report.alert()),
                Err(e) => (
                    report.unwritten_lines(&file_name(src)),
                    format!("{}: {e}", out.display()),
                ),
            },
            Err(e) => (e.lines, e.alert),
        };
        recover::append_log(&mut RealFs, src, now(), &lines);
        self.messages.push((title, alert));
    }
}

fn name_step(ui: &mut egui::Ui, o: &mut Options, src: PathBuf, mut name: String) -> Option<Step> {
    ui.heading(t("Name Recovered File"));
    ui.horizontal(|ui| {
        ui.label(t("Recovered file name:"));
        ui.text_edit_singleline(&mut name);
        // Another folder: the source's may refuse new files.
        if ui.button(t("Choose…")).clicked()
            && let Some(p) = crate::launch::save_file(
                rfd::FileDialog::new()
                    .set_title(t("Recovered file name:"))
                    .add_filter("FileMaker", &["fmp12"])
                    .set_file_name(file_name(Path::new(&name)))
                    .set_directory(src.parent().unwrap_or(Path::new("."))),
            )
        {
            name = p.to_string_lossy().into_owned();
        }
    });
    ui.separator();
    ui.label(egui::RichText::new(t("Advanced Recovery Options")).strong());
    ui.label(t("Generate new file:"));
    for (m, label) in [
        (Mode::AsIs, "Copy file blocks as-is"),
        (
            Mode::Logical,
            "Copy logical structure (same as Compacted Copy)",
        ),
        (Mode::Rebuild, "Scan and rebuild file (omit bad blocks)"),
    ] {
        ui.radio_value(&mut o.mode, m, t(label));
    }
    ui.indent("recover_boxes", |ui| {
        ui.add_enabled_ui(o.mode == Mode::Rebuild, |ui| {
            ui.checkbox(
                &mut o.schema,
                t("Scan record data; rebuild fields and tables (schema)"),
            );
            ui.checkbox(
                &mut o.structure,
                t("Scan and rebuild scripts, layouts, etc. (structure)"),
            );
        });
    });
    ui.horizontal(|ui| {
        ui.checkbox(&mut o.indexes, t("Rebuild field indexes"));
        ui.add_enabled_ui(o.indexes, |ui| {
            ui.radio_value(&mut o.index_timing, IndexTiming::Now, t("Now"));
            ui.radio_value(
                &mut o.index_timing,
                IndexTiming::Later,
                t("Later (as needed)"),
            );
        });
    });
    ui.checkbox(
        &mut o.clear_cache,
        t("Delete cached settings (page setup, sort order, etc.)"),
    );
    ui.checkbox(
        &mut o.bypass_startup,
        t("Bypass startup script and layout (full access required)"),
    );
    ui.horizontal(|ui| {
        if ui
            .add_enabled(!name.trim().is_empty(), egui::Button::new(t("Recover")))
            .clicked()
        {
            Some(Step::Confirm(src.clone(), name.clone()))
        } else if ui.button(t("Cancel")).clicked() {
            None
        } else {
            Some(Step::Name(src.clone(), name.clone()))
        }
    })
    .inner
}

fn file_name(p: &Path) -> String {
    p.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Now, on the computer's clock.
pub(crate) fn now() -> recover::LogTime {
    let ms = calc::functions::unix_now().as_millis() as i64;
    let off = calc::functions::utc_offset_secs() / 60;
    recover::LogTime::from_unix_millis(ms, off as i16)
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::kittest::Queryable;

    fn temp(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("basecraft-recover-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// STO-06 §2.1, §2.2: the dialogs' names, the check's alert with the
    /// log, and an output in another folder, named in the log.
    #[test]
    fn the_dialogs_from_the_check_to_the_recovered_file() {
        let (dir, other) = (temp("ui-a"), temp("ui-b"));
        let src = dir.join("Shop.fmp12");
        std::fs::write(&src, fmp12::schema_edit::new_file("Shop").unwrap()).unwrap();
        let mut h = crate::ui_tests::harness_for(App::default());
        i18n::set_french(Some(true));
        h.state_mut().open_recover();
        h.run_steps(4);
        h.get_by_label("Sélectionner un fichier endommagé");
        crate::value_lists_ui::OPEN_FILE.with(|p| *p.borrow_mut() = Some(src.clone()));
        let click = |h: &mut egui_kittest::Harness<'_, App>, label: &str| {
            h.get_by_label(label).click();
            h.run_steps(4);
        };
        click(&mut h, "Choisir…");
        click(&mut h, "Contrôler la cohérence...");
        h.get_by_label_contains(recover::CHECK_OK);
        click(&mut h, "Ouvrir fichier journal...");
        click(&mut h, "OK");
        click(&mut h, "Sélectionner");
        h.get_by_label("Contourner le script et le modèle de démarrage (Accès intégral requis)");
        let out = other.join("Autre.fmp12");
        crate::launch::SAVE_AS.with(|s| *s.borrow_mut() = Some(out.clone()));
        click(&mut h, "Choisir…");
        click(&mut h, "Récupérer");
        assert!(recover::check(&std::fs::read(&out).unwrap()).ok());
        let log = std::fs::read_to_string(recover::log_path(&src)).unwrap();
        assert!(
            log.contains("*** Récupération de 'Autre.fmp12' terminée"),
            "{log}"
        );
        i18n::set_french(None);
        for d in [dir, other] {
            let _ = std::fs::remove_dir_all(d);
        }
    }

    /// STO-01 §2.3, STO-02 §2.5: a damaged file is not opened, and
    /// FileMaker's alert names it, in the program's language.
    #[test]
    fn a_damaged_file_is_refused_with_its_name() {
        const PAGE: usize = 4096;
        let dir = temp("damaged");
        let src = dir.join("Shop.fmp12");
        let good = fmp12::schema_edit::new_file("Shop").unwrap();
        let leaf = fmstore::tree::leaf_starts(&good).unwrap()[1].1 as usize;
        for (page, says) in [
            (0, "“Shop.fmp12” is not a FileMaker file"),
            (
                1,
                "“Shop.fmp12” cannot be opened because it is damaged. Use the Recover command",
            ),
            (
                leaf,
                "“Shop.fmp12” cannot be opened because it is damaged. Use the Recover command",
            ),
        ] {
            let mut bytes = good.clone();
            bytes[page * PAGE..(page + 1) * PAGE].fill(0);
            std::fs::write(&src, &bytes).unwrap();
            let mut app = App::default();
            app.load_path(&src);
            assert!(app.doc.is_none() && app.error.is_none(), "{page}");
            let alert = fmstore::english::english(&app.messages[0].1);
            assert!(alert.starts_with(says), "{page}: {alert}");
            assert_eq!(std::fs::read(&src).unwrap(), bytes);
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A recovery whose file cannot be written is not logged as finished.
    #[test]
    fn an_unwritten_recovery_is_logged_as_failed() {
        let dir = temp("unwritten");
        let src = dir.join("Shop.fmp12");
        std::fs::write(&src, fmp12::schema_edit::new_file("Shop").unwrap()).unwrap();
        let mut app = App::default();
        app.run_recover(&src, "no such folder/New.fmp12", &Options::default());
        let log = std::fs::read_to_string(recover::log_path(&src)).unwrap();
        let last = log.lines().last().unwrap();
        assert!(
            last.contains("\t807\t") && last.contains("Shop.fmp12"),
            "{last}"
        );
        assert!(!log.contains("New.fmp12"), "{log}");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// The recovered file replaces neither the source, however its name is
    /// spelled, nor a file already there.
    #[test]
    fn recover_replaces_no_file() {
        let dir = std::env::temp_dir().join(format!("basecraft-recover-ui-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("Shop.fmp12");
        let bytes = fmp12::schema_edit::new_file("Shop").unwrap();
        std::fs::write(&src, &bytes).unwrap();
        std::fs::write(dir.join("Kept.fmp12"), b"kept").unwrap();
        let mut app = App::default();
        let mut names = vec!["Shop.fmp12", "./Shop.fmp12", "Kept.fmp12"];
        if cfg!(windows) {
            names.push("shop.FMP12");
        }
        for name in names {
            app.run_recover(&src, name, &Options::default());
            assert!(std::fs::read(&src).unwrap() == bytes, "{name}");
            assert_eq!(std::fs::read(dir.join("Kept.fmp12")).unwrap(), b"kept");
        }
        app.run_recover(&src, "New.fmp12", &Options::default());
        assert!(recover::check(&std::fs::read(dir.join("New.fmp12")).unwrap()).ok());
        let _ = std::fs::remove_dir_all(dir);
    }
}
