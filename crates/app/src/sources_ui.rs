//! SCH-05 in the app: File › Manage › External Data Sources… lists the
//! file's FileMaker data sources (catalog `20`, read by
//! `fmstore::occurrences::read_sources`) with their path lists as
//! FileMaker shows them back (`file:absent; file:dsx`). *Créer* adds one
//! with `fmstore::occurrences::add_source`, its lines typed as in
//! FileMaker (`file:dsx`, `file:../ds/dsx.fmp12`, `filewin:/C:/…`,
//! `$$chemin`), separated by `;` or line breaks. A source clicked in the
//! list fills Name and File Path: *Modifier* writes them back
//! (`fmstore::occurrences::set_source`), *Supprimer* deletes it
//! (`fmstore::occurrences::delete_source`, refused while an occurrence or
//! a value list uses it). Open File / Close File on a source are the
//! script engine's (`script::datafiles`). [`source_file`] reads a source's
//! file, for Specify Table and value lists of another file.
//!
//! SCH-05 v1.5 §2.5: *Type* FileMaker / ODBC; the ODBC panel (DSN with
//! *Définir...*, *Authentification*, *Filtrer les tables*), *Créer* and
//! *Modifier* greyed while the DSN is empty. *Définir...* opens
//! « Sélectionner la source des données ODBC », its list the driver
//! manager's DSNs (`engine::odbc::data_sources`, no connection made).
//! 🔸 An ODBC source's storage in catalog `20` is not specified: one is
//! not saved (an error says so). The user name and password *Définir...*
//! (calculations) and SPN do nothing yet.

use std::path::{Path, PathBuf};

use eframe::egui;
use fmstore::occurrences::{SourcePath, read_sources};

use crate::{App, i18n, wpf};

fn l(fr: &'static str, en: &'static str) -> &'static str {
    if i18n::french() { fr } else { en }
}

#[derive(Clone, Default)]
struct Dialog {
    name: String,
    paths: String,
    /// The source clicked in the list.
    selected: Option<u32>,
    error: Option<String>,
    /// *Type* ODBC chosen: its panel.
    odbc: Option<Odbc>,
}

/// §2.5 the ODBC panel.
#[derive(Clone)]
struct Odbc {
    dsn: String,
    /// *Authentification*: 0 ask, 1 set (user name, password), 2 Windows.
    auth: u8,
    user: String,
    password: String,
    spn: String,
    /// *Nom de catalogue*, *de schéma*, *de table*.
    filters: [String; 3],
    /// *Filtrer par type* : *Tables*, *Vues*, *Tables système*.
    types: [bool; 3],
    /// « Sélectionner la source des données ODBC » open: the DSNs (name,
    /// driver) and the row selected.
    pick: Option<(Dsns, Option<usize>)>,
}

/// DSNs: name and driver.
type Dsns = Vec<(String, String)>;

impl Default for Odbc {
    fn default() -> Self {
        Self {
            dsn: String::new(),
            auth: 0,
            user: String::new(),
            password: String::new(),
            spn: String::new(),
            filters: Default::default(),
            types: [true, false, false],
            pick: None,
        }
    }
}

/// The DSNs « Sélectionner la source des données ODBC » lists (none in
/// the tests: the driver manager is not touched there).
fn dsns() -> Vec<(String, String)> {
    if cfg!(test) {
        return Vec::new();
    }
    engine::odbc::data_sources().unwrap_or_default()
}

/// The file of FileMaker data source `id` of the file `bytes` whose folder
/// is `dir` (SCH-05 §2.4: its lines in order, the first file found). No
/// script runs here: a `$$variable` line reads as empty.
pub(crate) fn source_path(bytes: &[u8], dir: Option<&Path>, id: u32) -> Option<PathBuf> {
    let s = read_sources(bytes).ok()?.remove(&id)?;
    let none = |_: &str| String::new();
    fmstore::runtime::resolve_paths(dir?, &s.paths, &none, &fmstore::runtime::RealFs).ok()
}

/// [`source_path`]'s file, read; `None` when missing or not readable.
pub(crate) fn source_file(bytes: &[u8], dir: Option<&Path>, id: u32) -> Option<fmp12::File> {
    let b = std::fs::read(source_path(bytes, dir, id)?).ok()?;
    fmp12::File::from_bytes(b).ok()
}

fn path_lines(paths: &str) -> Vec<SourcePath> {
    paths
        .split([';', '\r', '\n'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(SourcePath::parse)
        .collect()
}

fn dialog_id() -> egui::Id {
    egui::Id::NULL.with("data_sources")
}

impl App {
    /// File › Manage › External Data Sources…
    pub(crate) fn open_data_sources(&mut self, ctx: &egui::Context) {
        self.open_data_sources_as(ctx, false);
    }

    /// The same, *Type* ODBC chosen when `odbc` (SCH-05 §2.6's « Ajouter
    /// source de données ODBC... »).
    pub(crate) fn open_data_sources_as(&mut self, ctx: &egui::Context, odbc: bool) {
        if self.doc.is_some() {
            let d = Dialog {
                odbc: odbc.then(Odbc::default),
                ..Default::default()
            };
            ctx.data_mut(|m| m.insert_temp(dialog_id(), d));
        }
    }

    /// Adds data source `name` with the path lines of `paths` (SCH-05
    /// §2.2) and gives Open File its lines; its id.
    pub(crate) fn add_data_source(&mut self, name: &str, paths: &str) -> Result<u32, String> {
        let d = self.doc.as_mut().ok_or("no file")?;
        let lines = path_lines(paths);
        let (user, account) = crate::author_names(d);
        let who = fmstore::tables::Author {
            user: &user,
            account: &account,
        };
        let mut b = d.file.bytes().to_vec();
        let lay = fmstore::update::Layout::default();
        let id = fmstore::occurrences::add_source(&mut b, name, &lines, who, lay)
            .map_err(|e| e.to_string())?;
        d.file = d.file.replaced(b).map_err(|e| e.to_string())?;
        self.dirty = true;
        if let Some(e) = self.engine.as_mut() {
            e.more.sources.insert(id, lines);
        }
        Ok(id)
    }

    /// Gives data source `id` the name `name` and the path lines of
    /// `paths` (SCH-05 §2.1, §2.2).
    pub(crate) fn set_data_source(
        &mut self,
        id: u32,
        name: &str,
        paths: &str,
    ) -> Result<(), String> {
        let lines = path_lines(paths);
        self.write_sources(|b, who, lay| {
            fmstore::occurrences::set_source(b, id, name, &lines, who, lay)
        })?;
        if let Some(e) = self.engine.as_mut() {
            e.more.sources.insert(id, lines);
        }
        self.refresh_external_lists();
        Ok(())
    }

    /// Deletes data source `id`; refused while it is used.
    pub(crate) fn delete_data_source(&mut self, id: u32) -> Result<(), String> {
        self.write_sources(|b, who, lay| fmstore::occurrences::delete_source(b, id, who, lay))?;
        if let Some(e) = self.engine.as_mut() {
            e.more.sources.remove(&id);
        }
        Ok(())
    }

    fn write_sources(
        &mut self,
        f: impl FnOnce(
            &mut Vec<u8>,
            fmstore::tables::Author<'_>,
            fmstore::update::Layout,
        ) -> Result<(), fmstore::occurrences::GraphError>,
    ) -> Result<(), String> {
        let d = self.doc.as_mut().ok_or("no file")?;
        let (user, account) = crate::author_names(d);
        let who = fmstore::tables::Author {
            user: &user,
            account: &account,
        };
        let mut b = d.file.bytes().to_vec();
        f(&mut b, who, fmstore::update::Layout::default()).map_err(|e| e.to_string())?;
        d.file = d.file.replaced(b).map_err(|e| e.to_string())?;
        self.dirty = true;
        Ok(())
    }

    /// SCH-06 §2.3 (`e1`, `e2`): the items of every value list of another
    /// file this file uses, read from the files of their data sources
    /// ([`source_file`]); a file that cannot be read gives none.
    pub(crate) fn refresh_external_lists(&mut self) {
        use fmp12::valuelists::Source;
        let Some(d) = self.doc.as_mut() else { return };
        let dir = d.path.as_deref().and_then(Path::parent);
        let mut files = std::collections::BTreeMap::new();
        let mut out = std::collections::BTreeMap::new();
        for v in &d.db.value_lists {
            let Source::External { source, list } = v.source else {
                continue;
            };
            let db = files.entry(source).or_insert_with(|| {
                let f = source_file(d.file.bytes(), dir, source)?;
                engine::Database::load(&f).ok()
            });
            if let Some(db) = db {
                out.insert((source, list), db.value_list_values(list));
            }
        }
        d.db.external_lists = out;
    }

    /// Manage External Data Sources while it is open.
    pub(crate) fn data_sources_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut dlg) = ctx.data(|m| m.get_temp::<Dialog>(dialog_id())) else {
            return;
        };
        let Some(d) = self.doc.as_ref() else { return };
        let sources: Vec<(u32, String, String)> = read_sources(d.file.bytes())
            .unwrap_or_default()
            .into_values()
            .map(|s| {
                let p: Vec<String> = s.paths.iter().map(SourcePath::display).collect();
                (s.id, s.name, p.join("; "))
            })
            .collect();
        let title = format!(
            "{} “{}”",
            l(
                "Gérer les sources de données externes pour",
                "Manage External Data Sources for"
            ),
            d.name
        );
        let (mut close, mut create, mut modify, mut delete) = (false, false, false, false);
        let h = if dlg.odbc.is_some() { 640.0 } else { 410.0 };
        let shut = wpf::dialog(ctx, "data_sources", &title, [560.0, h], |ui| {
            use wpf::{INK, at};
            // Client coordinates (the title bar is above them).
            let o = ui.max_rect().min;
            wpf::list_box(
                ui,
                at(o, [12.0, 12.0, 536.0, 200.0]),
                crate::chrome::rgb(0x828790),
            );
            wpf::header_cell(ui, at(o, [13.0, 13.0, 180.0, 22.0]), l("Nom", "Name"));
            let r = at(o, [193.0, 13.0, 354.0, 22.0]);
            wpf::header_cell(ui, r, l("Chemins d'accès", "File Paths"));
            for (i, (id, name, paths)) in sources.iter().enumerate() {
                let y = 37.0 + 20.0 * i as f32;
                let r = at(o, [13.0, y, 534.0, 20.0]);
                if dlg.selected == Some(*id) {
                    ui.painter()
                        .rect_filled(r, 0.0, crate::chrome::rgb(0xCCE8FF));
                }
                let hits = [
                    wpf::row(ui, r, ("ds_row", *id)),
                    wpf::cell(ui, at(o, [18.0, y, 170.0, 20.0]), 170.0, name, INK),
                    wpf::cell(ui, at(o, [198.0, y, 344.0, 20.0]), 344.0, paths, INK),
                ];
                if hits.iter().any(|h| h.clicked()) {
                    dlg.selected = Some(*id);
                    dlg.name = name.clone();
                    dlg.paths = paths.clone();
                    dlg.error = None;
                }
            }
            wpf::text(ui, o, 12.0, 228.0, l("Nom :", "Name:"), INK);
            let r = at(o, [130.0, 224.0, 418.0, 22.0]);
            wpf::text_box(ui, r, &mut dlg.name, l("Nom", "Name"), true);
            // §2.5 *Type* : FileMaker (selected), ODBC.
            wpf::text(ui, o, 12.0, 258.0, l("Type :", "Type:"), INK);
            if wpf::radio(ui, o, 130.0, 258.0, "FileMaker", dlg.odbc.is_none(), true) {
                dlg.odbc = None;
            }
            if wpf::radio(ui, o, 230.0, 258.0, "ODBC", dlg.odbc.is_some(), true)
                && dlg.odbc.is_none()
            {
                dlg.odbc = Some(Odbc::default());
            }
            let (err_y, bottom) = match dlg.odbc.as_mut() {
                None => {
                    let caption = l("Chemin d'accès :", "File Path:");
                    wpf::text(ui, o, 12.0, 288.0, caption, INK);
                    let r = at(o, [130.0, 284.0, 418.0, 22.0]);
                    wpf::text_box(
                        ui,
                        r,
                        &mut dlg.paths,
                        l("Chemin d'accès", "File Path"),
                        true,
                    );
                    (318.0, 376.0)
                }
                Some(x) => {
                    odbc_panel(ui, o, x);
                    (584.0, 606.0)
                }
            };
            if let Some(e) = &dlg.error {
                wpf::text(ui, o, 12.0, err_y, e, crate::chrome::rgb(0xC00000));
            }
            // §2.5: OK stays greyed while the source is incomplete (an
            // ODBC one without a DSN).
            let filled = match &dlg.odbc {
                None => !dlg.paths.trim().is_empty(),
                Some(x) => !x.dsn.is_empty(),
            };
            let ready = !dlg.name.trim().is_empty() && filled;
            if wpf::button(
                ui,
                at(o, [12.0, bottom, 75.0, 22.0]),
                l("Créer", "Create"),
                ready,
                false,
            )
            .clicked()
            {
                create = true;
            }
            let sel = dlg.selected.is_some();
            let r = at(o, [93.0, bottom, 75.0, 22.0]);
            if wpf::button(ui, r, l("Modifier", "Edit"), ready && sel, false).clicked() {
                modify = true;
            }
            let r = at(o, [174.0, bottom, 75.0, 22.0]);
            if wpf::button(ui, r, l("Supprimer", "Delete"), sel, false).clicked() {
                delete = true;
            }
            if wpf::button(ui, at(o, [473.0, bottom, 75.0, 22.0]), "OK", true, true).clicked() {
                close = true;
            }
        });
        if let Some(x) = dlg.odbc.as_mut() {
            dsn_dialog(ctx, x);
        }
        if dlg.odbc.is_some() && (create || modify) {
            (create, modify) = (false, false);
            dlg.error = Some(
                l(
                    "BaseCraft ne peut pas encore enregistrer une source ODBC.",
                    "BaseCraft cannot store an ODBC data source yet.",
                )
                .into(),
            );
        }
        if create {
            let (name, paths) = (dlg.name.trim().to_string(), dlg.paths.clone());
            match self.add_data_source(&name, &paths) {
                Ok(_) => dlg = Dialog::default(),
                Err(e) => dlg.error = Some(e),
            }
        }
        if let Some(id) = dlg.selected.filter(|_| modify || delete) {
            let r = if modify {
                let name = dlg.name.trim().to_string();
                self.set_data_source(id, &name, &dlg.paths.clone())
            } else {
                self.delete_data_source(id)
            };
            match r {
                Ok(()) => dlg = Dialog::default(),
                Err(e) => dlg.error = Some(e),
            }
        }
        ctx.data_mut(|m| {
            if close || shut {
                m.remove::<Dialog>(dialog_id());
            } else {
                m.insert_temp(dialog_id(), dlg);
            }
        });
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use fmstore::scripts::{
        Geometry, ScriptDef, Step, Target, close_file, create_script, new_window_with, open_file,
        select_window,
    };

    use crate::App;
    use crate::ui_tests::shop_app;

    /// SCH-05 v1.5 E02–E04: *Type* FileMaker selected, *Créer* greyed;
    /// ODBC chosen and a name typed, still greyed (no DSN); the DSN's
    /// *Définir...* opens « Select ODBC Data Source », its list empty
    /// here (the driver manager is not touched in tests), OK greyed; a
    /// DSN set enables *Créer*, which stores nothing (🔸).
    #[test]
    fn odbc_panel() {
        use egui_kittest::kittest::{NodeT, Queryable};
        let mut h = crate::ui_tests::harness_for(shop_app());
        h.run_steps(2);
        let ctx = h.ctx.clone();
        h.state_mut().open_data_sources(&ctx);
        h.run_steps(2);
        let on = |h: &egui_kittest::Harness<'_, App>, l: &str| {
            !h.get_by_label(l).accesskit_node().is_disabled()
        };
        assert!(!on(&h, "Create"), "E02");
        h.get_by_label("ODBC").click();
        h.run_steps(2);
        let edit = |f: &dyn Fn(&mut super::Dialog)| {
            let mut dlg = ctx
                .data(|m| m.get_temp::<super::Dialog>(super::dialog_id()))
                .unwrap();
            f(&mut dlg);
            ctx.data_mut(|m| m.insert_temp(super::dialog_id(), dlg));
        };
        edit(&|d| d.name = "OD1".into());
        h.run_steps(2);
        assert!(!on(&h, "Create"), "E03");
        h.get_all_by_label("Specify...").next().unwrap().click();
        h.run_steps(3);
        h.get_by_label("Data Source Name");
        h.get_by_label("Driver");
        assert!(
            h.get_all_by_label("OK")
                .any(|n| n.accesskit_node().is_disabled()),
            "E04"
        );
        h.get_by_label("Cancel").click();
        h.run_steps(2);
        edit(&|d| d.odbc.as_mut().unwrap().dsn = "dsn1".into());
        h.run_steps(2);
        assert!(on(&h, "Create"));
        let before = h.state().doc.as_ref().unwrap().file.bytes().to_vec();
        h.get_by_label("Create").click();
        h.run_steps(2);
        assert_eq!(h.state().doc.as_ref().unwrap().file.bytes(), &before[..]);
    }

    /// SCH-05 through BaseCraft: the sources added as the dialog does,
    /// X06 (the stored path list of `rel`), then X01–X05 and §2.4's other
    /// rows with Open File / Close File steps written into the file by
    /// `fmstore::scripts` and run by BaseCraft's script engine, from a
    /// folder `ds` holding `dsx.fmp12` but no `vlx` and no `absent`.
    #[test]
    fn data_sources_vectors() {
        let dir = std::env::temp_dir().join(format!("basecraft_sch05_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("ds")).unwrap();
        std::fs::write(dir.join("ds").join("dsx.fmp12"), b"x").unwrap();
        let mut app = shop_app();
        let mut id = std::collections::BTreeMap::new();
        for (name, paths) in [
            ("multi", "file:absent; file:dsx"),
            ("vlx", "file:vlx"),
            ("var", "$$chemin"),
            ("mac", "filemac:/Vol/dir/dsx.fmp12"),
            ("rel", "file:../ds/dsx.fmp12"),
        ] {
            id.insert(name, app.add_data_source(name, paths).unwrap());
        }
        let d = app.doc.as_mut().unwrap();
        let rel = &fmstore::occurrences::read_sources(d.file.bytes()).unwrap()[&id["rel"]];
        let raw = fmstore::occurrences::encode_paths(&rel.paths).unwrap();
        let hex: String = raw.iter().map(|b| format!("{b:02X}")).collect();
        assert_eq!(
            hex, "00000001043C33363F054132DBDA3E29DA093E2922743C372A6B68",
            "X06"
        );
        // One script per step, then the engine reads the file again.
        let mut b = d.file.bytes().to_vec();
        let mut script = |steps: Vec<Step>| {
            let def = ScriptDef {
                name: format!("s{}", b.len()),
                steps,
                ..Default::default()
            };
            create_script(&mut b, &def, None, fmp12::save::AUTHOR, Default::default()).unwrap()
        };
        let calc = |t: &str| {
            let c = fmstore::containers::text_constant(t).unwrap();
            fmstore::scripts::Calc {
                source: c.clone(),
                exec: c,
            }
        };
        let steps = [
            ("X01", script(vec![open_file(id["multi"], true)])),
            ("X02", script(vec![close_file(id["multi"])])),
            ("X03", script(vec![open_file(id["vlx"], true)])),
            ("var", script(vec![open_file(id["var"], true)])),
            ("X05", script(vec![open_file(id["mac"], true)])),
            ("rel", script(vec![open_file(id["rel"], true)])),
            ("X10", script(vec![open_file(id["multi"], false)])),
            (
                "new P2b",
                script(vec![new_window_with(
                    Some(calc("P2b")),
                    Geometry::default(),
                )]),
            ),
            (
                "select M2",
                script(vec![select_window(Target::named(calc("M2")))]),
            ),
        ];
        d.file = d.file.replaced(b).unwrap();
        d.path = Some(dir.join("ds").join("ds.fmp12"));
        app.engine = script::Engine::load(&d.file).ok();
        let eval = |app: &mut App, src: &str| {
            let d = app.doc.as_ref().unwrap();
            let e = app.engine.as_ref().unwrap();
            let c = script::text::Names {
                db: &d.db,
                scripts: &e.scripts,
            }
            .compile(src)
            .unwrap();
            let v = app.with_host(|e, h| e.evaluate(h, &c)).unwrap().unwrap();
            v.to_text().replace('\r', ",")
        };
        let names = |app: &mut App| eval(app, "DatabaseNames");
        let run = |app: &mut App, case: &str, chemin: Option<&str>| {
            let e = app.engine.as_mut().unwrap();
            if let Some(v) = chemin {
                e.session
                    .globals
                    .insert(("$$chemin".into(), 1), calc::Value::text(v));
            }
            let s = steps.iter().find(|(c, _)| *c == case).unwrap().1;
            app.with_host(|e, h| e.perform(h, s, None))
                .unwrap()
                .last_error
        };
        let file = names(&mut app);
        assert_eq!(run(&mut app, "X01", None), 0, "X01");
        assert_eq!(names(&mut app), format!("{file},dsx"), "X01 DatabaseNames");
        assert!(!app.window_names().iter().any(|w| w == "dsx"), "X01 hidden");
        assert_eq!(run(&mut app, "X02", None), 0, "X02");
        assert_eq!(names(&mut app), file, "X02 DatabaseNames");
        // SCH-05 v1.2 X10: « masqué » off; the script stays in its window.
        let win = app.front_name();
        assert_eq!(run(&mut app, "X10", None), 0, "X10");
        assert_eq!(eval(&mut app, "Get ( WindowName )"), win, "X10 window");
        // X11 with the other file's window open in front (as
        // `UiRequest::ShowFile` opens it; its fake file here cannot be read).
        let mut m2 = shop_app();
        let m2d = m2.doc.as_mut().unwrap();
        m2d.name = "M2".into();
        m2d.path = Some(dir.join("ds").join("dsx.fmp12"));
        m2.win.name = "M2".into();
        m2.win.z = script::stack_stamp();
        app.others.push(m2);
        let all = "WindowNames";
        let mine = "WindowNames ( \"\" )";
        let get = "Get ( WindowName )";
        // v1.4 X13: the stacking order, front first, across files.
        assert_eq!(eval(&mut app, all), format!("M2,{win}"), "X13 Open File");
        assert_eq!(eval(&mut app, mine), win, "X11 \"\"");
        let own = format!("WindowNames ( \"{file}\" )");
        assert_eq!(eval(&mut app, &own), win, "X11 own");
        assert_eq!(eval(&mut app, "WindowNames ( \"M2\" )"), "M2", "X11 M2");
        assert_eq!(run(&mut app, "new P2b", None), 0, "X13 New Window");
        assert_eq!(
            eval(&mut app, all),
            format!("P2b,M2,{win}"),
            "X13 New Window"
        );
        assert_eq!(
            eval(&mut app, mine),
            format!("P2b,{win}"),
            "X13 New Window \"\""
        );
        assert_eq!(run(&mut app, "select M2", None), 0, "X13 Select Window");
        assert_eq!(
            eval(&mut app, all),
            format!("M2,P2b,{win}"),
            "X13 Select Window"
        );
        assert_eq!(
            eval(&mut app, mine),
            format!("P2b,{win}"),
            "X13 Select \"\""
        );
        assert_eq!(eval(&mut app, get), "P2b", "X13 the script's file's window");
        // v1.4: a calculation outside any script (a calculation field's
        // evaluation) sees the same list.
        crate::windows::list_files(&mut app);
        let d = app.doc.as_ref().unwrap();
        let v =
            d.db.eval_source(all, 0, 0, None)
                .to_text()
                .replace('\r', ",");
        assert_eq!(v, format!("M2,P2b,{win}"), "X13 calculation field");
        // v1.3 X12: Close File closes the window Open File opened.
        assert_eq!(run(&mut app, "X02", None), 0, "X12");
        assert!(app.others.is_empty(), "X12 window closed");
        assert_eq!(
            eval(&mut app, all),
            format!("P2b,{win}"),
            "X12 / X13 Close File"
        );
        assert_eq!(run(&mut app, "X02", None), 0, "X02 again");
        assert_eq!(run(&mut app, "X03", None), 100, "X03");
        assert_eq!(run(&mut app, "var", Some("")), 802, "X04");
        assert_eq!(
            run(&mut app, "var", Some("file:absent")),
            100,
            "§2.4 var absent"
        );
        assert_eq!(run(&mut app, "var", Some("file:dsx")), 0, "§2.4 var dsx");
        assert_eq!(run(&mut app, "X05", None), 100, "X05");
        assert_eq!(run(&mut app, "rel", None), 0, "§2.4 rel");
        // Opened twice through two sources: listed once.
        assert_eq!(names(&mut app), format!("{file},dsx"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// §2.5 the ODBC panel, under *Type*.
fn odbc_panel(ui: &mut egui::Ui, o: egui::Pos2, x: &mut Odbc) {
    use wpf::{INK, at};
    wpf::text(ui, o, 12.0, 288.0, l("DSN :", "DSN:"), INK);
    let mut shown = x.dsn.clone();
    wpf::text_box(
        ui,
        at(o, [130.0, 284.0, 330.0, 22.0]),
        &mut shown,
        "DSN",
        false,
    );
    if wpf::button(
        ui,
        at(o, [466.0, 284.0, 82.0, 22.0]),
        l("Définir...", "Specify..."),
        true,
        false,
    )
    .clicked()
    {
        x.pick = Some((dsns(), None));
    }
    wpf::text(
        ui,
        o,
        12.0,
        318.0,
        l("Authentification", "Authentication"),
        INK,
    );
    let ask = l(
        "Demander le nom d'utilisateur et le mot de passe",
        "Prompt user for user name and password",
    );
    let set = l(
        "Définir le nom d'utilisateur et le mot de passe (pour tous les utilisateurs)",
        "Specify user name and password (applies to all users)",
    );
    let sso = l(
        "Utiliser l'authentification Windows (Single Sign-on)",
        "Use Windows authentication (Single Sign-on)",
    );
    for (i, (label, y)) in [(ask, 318.0), (set, 340.0), (sso, 416.0)]
        .into_iter()
        .enumerate()
    {
        if wpf::radio(ui, o, 130.0, y, label, x.auth == i as u8, true) {
            x.auth = i as u8;
        }
    }
    let on = x.auth == 1;
    let user = l("Nom d'utilisateur :", "User name:");
    wpf::text(ui, o, 150.0, 362.0, user, INK);
    wpf::text_box(
        ui,
        at(o, [290.0, 358.0, 170.0, 22.0]),
        &mut x.user,
        user,
        on,
    );
    let password = l("Mot de passe :", "Password:");
    wpf::text(ui, o, 150.0, 390.0, password, INK);
    let r = at(o, [290.0, 386.0, 170.0, 22.0]);
    let resp = ui
        .add_enabled_ui(on, |ui| {
            ui.put(
                r,
                egui::TextEdit::singleline(&mut x.password).password(true),
            )
        })
        .inner;
    ui.ctx()
        .accesskit_node_builder(resp.id, |n| n.set_label(password));
    for (y, name) in [(358.0, "user"), (386.0, "password")] {
        let r = at(o, [466.0, y, 82.0, 22.0]);
        let _ = ui.push_id(name, |ui| {
            wpf::button(ui, r, l("Définir...", "Specify..."), on, false)
        });
    }
    wpf::text(ui, o, 150.0, 440.0, "SPN:", INK);
    let r = at(o, [290.0, 436.0, 170.0, 22.0]);
    wpf::text_box(ui, r, &mut x.spn, "SPN", x.auth == 2);
    wpf::text(
        ui,
        o,
        12.0,
        470.0,
        l("Filtrer les tables", "Filter Tables"),
        INK,
    );
    let names = [
        l("Nom de catalogue :", "Catalog name:"),
        l("Nom de schéma :", "Schema name:"),
        l("Nom de table :", "Table name:"),
    ];
    for (i, (name, f)) in names.into_iter().zip(x.filters.iter_mut()).enumerate() {
        let y = 470.0 + 28.0 * i as f32;
        wpf::text(ui, o, 130.0, y + 4.0, name, INK);
        wpf::text_box(ui, at(o, [290.0, y, 258.0, 22.0]), f, name, true);
    }
    wpf::text(
        ui,
        o,
        130.0,
        558.0,
        l("Filtrer par type :", "Filter by type:"),
        INK,
    );
    let kinds = [
        (l("Tables", "Tables"), 260.0),
        (l("Vues", "Views"), 330.0),
        (l("Tables système", "System Tables"), 400.0),
    ];
    for ((label, xx), on) in kinds.into_iter().zip(x.types.iter_mut()) {
        wpf::check(ui, o, xx, 558.0, label, on, true);
    }
}

/// « Sélectionner la source des données ODBC » (§2.5): the configured
/// DSNs, name and driver; OK greyed with no row selected.
fn dsn_dialog(ctx: &egui::Context, x: &mut Odbc) {
    use wpf::{INK, at};
    let Some((list, mut sel)) = x.pick.take() else {
        return;
    };
    let mut done = None;
    let title = l(
        "Sélectionner la source des données ODBC",
        "Select ODBC Data Source",
    );
    let shut = wpf::dialog(ctx, "odbc_dsn", title, [440.0, 330.0], |ui| {
        // Client coordinates (the title bar is above them).
        let o = ui.max_rect().min;
        let text = l(
            "Sélectionnez l'une des sources de données configurées sur votre ordinateur.",
            "Select one of the data sources configured on your computer.",
        );
        wpf::text(ui, o, 12.0, 12.0, text, INK);
        let note = l(
            "(Vous pouvez définir des sources de données supplémentaires en suivant les procédures décrites dans la documentation de chaque pilote ODBC.)",
            "(You can define more data sources by following the procedures in each ODBC driver's documentation.)",
        );
        wpf::para(ui, at(o, [12.0, 32.0, 416.0, 34.0]), note);
        wpf::list_box(
            ui,
            at(o, [12.0, 72.0, 416.0, 208.0]),
            crate::chrome::rgb(0x828790),
        );
        let name = l("Nom de la source de données", "Data Source Name");
        wpf::header_cell(ui, at(o, [13.0, 73.0, 220.0, 22.0]), name);
        wpf::header_cell(ui, at(o, [233.0, 73.0, 194.0, 22.0]), l("Pilote", "Driver"));
        for (i, (dsn, driver)) in list.iter().enumerate() {
            let y = 97.0 + 20.0 * i as f32;
            let r = at(o, [13.0, y, 414.0, 20.0]);
            if sel == Some(i) {
                ui.painter()
                    .rect_filled(r, 0.0, crate::chrome::rgb(0xCCE8FF));
            }
            let hits = [
                wpf::row(ui, r, ("dsn_row", i)),
                wpf::cell(ui, at(o, [18.0, y, 210.0, 20.0]), 210.0, dsn, INK),
                wpf::cell(ui, at(o, [238.0, y, 184.0, 20.0]), 184.0, driver, INK),
            ];
            if hits.iter().any(|h| h.clicked()) {
                sel = Some(i);
            }
        }
        if wpf::button(
            ui,
            at(o, [272.0, 292.0, 75.0, 22.0]),
            "OK",
            sel.is_some(),
            true,
        )
        .clicked()
        {
            done = Some(true);
        }
        let cancel = l("Annuler", "Cancel");
        if wpf::button(ui, at(o, [353.0, 292.0, 75.0, 22.0]), cancel, true, false).clicked() {
            done = Some(false);
        }
    });
    match (done, shut) {
        (Some(true), _) => {
            if let Some((dsn, _)) = sel.and_then(|i| list.get(i)) {
                x.dsn = dsn.clone();
            }
        }
        (Some(false), _) | (None, true) => {}
        (None, false) => x.pick = Some((list, sel)),
    }
}
