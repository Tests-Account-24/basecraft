//! SCH-05 in the app: File › Manage › External Data Sources… lists the
//! file's FileMaker data sources (catalog `20`, read by
//! `fmstore::occurrences::read_sources`) with their path lists as
//! FileMaker shows them back (`file:absent; file:dsx`). *Créer* adds one
//! with `fmstore::occurrences::add_source`, its lines typed as in
//! FileMaker (`file:dsx`, `file:../ds/dsx.fmp12`, `filewin:/C:/…`,
//! `$$chemin`), separated by `;` or line breaks. Editing and deleting a
//! source are not offered (`fmstore` writes neither). Open File / Close
//! File on a source are the script engine's (`script::datafiles`).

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
    error: Option<String>,
}

fn dialog_id() -> egui::Id {
    egui::Id::NULL.with("data_sources")
}

impl App {
    /// File › Manage › External Data Sources…
    pub(crate) fn open_data_sources(&mut self, ctx: &egui::Context) {
        if self.doc.is_some() {
            ctx.data_mut(|m| m.insert_temp(dialog_id(), Dialog::default()));
        }
    }

    /// Adds data source `name` with the path lines of `paths` (SCH-05
    /// §2.2) and gives Open File its lines; its id.
    pub(crate) fn add_data_source(&mut self, name: &str, paths: &str) -> Result<u32, String> {
        let d = self.doc.as_mut().ok_or("no file")?;
        let lines: Vec<SourcePath> = paths
            .split([';', '\r', '\n'])
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(SourcePath::parse)
            .collect();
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

    /// Manage External Data Sources while it is open.
    pub(crate) fn data_sources_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut dlg) = ctx.data(|m| m.get_temp::<Dialog>(dialog_id())) else {
            return;
        };
        let Some(d) = self.doc.as_ref() else { return };
        let sources: Vec<(String, String)> = read_sources(d.file.bytes())
            .unwrap_or_default()
            .into_values()
            .map(|s| {
                let p: Vec<String> = s.paths.iter().map(SourcePath::display).collect();
                (s.name, p.join("; "))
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
        let (mut close, mut create) = (false, false);
        let shut = wpf::dialog(ctx, "data_sources", &title, [560.0, 380.0], |ui| {
            use wpf::{INK, at};
            let o = wpf::origin(ui);
            wpf::list_box(
                ui,
                at(o, [12.0, 12.0, 536.0, 200.0]),
                crate::chrome::rgb(0x828790),
            );
            wpf::header_cell(ui, at(o, [13.0, 13.0, 180.0, 22.0]), l("Nom", "Name"));
            let r = at(o, [193.0, 13.0, 354.0, 22.0]);
            wpf::header_cell(ui, r, l("Chemins d'accès", "File Paths"));
            for (i, (name, paths)) in sources.iter().enumerate() {
                let y = 37.0 + 20.0 * i as f32;
                wpf::cell(ui, at(o, [18.0, y, 170.0, 20.0]), 170.0, name, INK);
                wpf::cell(ui, at(o, [198.0, y, 344.0, 20.0]), 344.0, paths, INK);
            }
            wpf::text(ui, o, 12.0, 228.0, l("Nom :", "Name:"), INK);
            let r = at(o, [130.0, 224.0, 418.0, 22.0]);
            wpf::text_box(ui, r, &mut dlg.name, l("Nom", "Name"), true);
            let caption = l("Chemin d'accès :", "File Path:");
            wpf::text(ui, o, 12.0, 258.0, caption, INK);
            let r = at(o, [130.0, 254.0, 418.0, 22.0]);
            wpf::text_box(
                ui,
                r,
                &mut dlg.paths,
                l("Chemin d'accès", "File Path"),
                true,
            );
            if let Some(e) = &dlg.error {
                wpf::text(ui, o, 12.0, 288.0, e, crate::chrome::rgb(0xC00000));
            }
            let ready = !dlg.name.trim().is_empty() && !dlg.paths.trim().is_empty();
            if wpf::button(
                ui,
                at(o, [12.0, 346.0, 75.0, 22.0]),
                l("Créer", "Create"),
                ready,
                false,
            )
            .clicked()
            {
                create = true;
            }
            if wpf::button(ui, at(o, [473.0, 346.0, 75.0, 22.0]), "OK", true, true).clicked() {
                close = true;
            }
        });
        if create {
            let (name, paths) = (dlg.name.trim().to_string(), dlg.paths.clone());
            match self.add_data_source(&name, &paths) {
                Ok(_) => dlg = Dialog::default(),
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
