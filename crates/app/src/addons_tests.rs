//! Add-ons from the package to the file and back: what a package keeps of
//! a file, and what an install and an uninstall do to one.

#![allow(clippy::unwrap_used)]

use eframe::egui;
use egui_kittest::kittest::Queryable;
use fmp12::schema::{AutoStamp, DataType};
use fmp12::schema_edit::{
    AutoEnter, FieldSpec, FieldType, RelationshipSpec, Storage, ValidationSpec,
};
use fmstore::addons::Files;
use fmstore::layouts::{self, Bounds, NewObject, Place};
use fmstore::runtime::RealFs;

use crate::{App, addons_ui};

const WHO: fmstore::tables::Author<'static> = fmstore::tables::Author {
    user: "u",
    account: "Admin",
};

fn app_of(name: &str, bytes: Vec<u8>) -> App {
    let mut a = App::default();
    a.open(name.into(), bytes);
    a
}

/// A file with a table `table`, its occurrence and its layout.
fn plain(name: &str, table: &str) -> App {
    app_of(name, fmp12::schema_edit::new_file(table).unwrap())
}

fn bytes(a: &App) -> Vec<u8> {
    let d = a.doc.as_ref().unwrap();
    crate::saved_bytes(d, Some(&a.engine.as_ref().unwrap().scripts)).unwrap()
}

/// `b`, the file of `a`, with two scripts.
fn with_scripts(a: &App, b: Vec<u8>, price: u32, lines: u32) -> Vec<u8> {
    use fmp12::scripts::{
        DialogButton, FieldRef, LayoutDest, RecordDest, Script, Step, StepParams as P,
    };
    let db = &a.doc.as_ref().unwrap().db;
    let names = script::text::Names { db, scripts: &[] };
    let calc = |s: &str| Some(names.compile(s).unwrap());
    let to = db
        .occurrences
        .iter()
        .find(|o| o.base_table != lines)
        .unwrap()
        .id;
    let step = |code: u16, params: P| Step {
        params,
        ..Step::new(code)
    };
    let field = Some(FieldRef {
        to,
        field: price,
        repetition: 1,
    });
    let add_up = vec![
        step(68, P::Condition(calc("Items::Price > 2.5"))),
        step(
            141,
            P::SetVariable {
                name: "$sum".into(),
                value: calc("Items::Price + 0.5"),
                repetition: None,
            },
        ),
        step(
            76,
            P::SetField {
                field,
                value: calc("$sum"),
                repetition: None,
            },
        ),
        step(70, P::None),
        step(103, P::ExitScript(calc("\"a\" & 1.5"))),
    ];
    let ask = vec![
        step(89, P::Comment("Asks, then adds".into())),
        step(
            6,
            P::GoToLayout {
                dest: LayoutDest::Layout(db.layouts[0].id),
                animation: 0,
            },
        ),
        step(
            16,
            P::GoToRecord {
                dest: RecordDest::Last,
                exit_after_last: false,
                dialog: false,
            },
        ),
        step(
            87,
            P::ShowCustomDialog {
                title: calc("\"Title\""),
                message: calc("\"Price: \" & Items::Price"),
                buttons: vec![DialogButton {
                    label: calc("\"OK\""),
                    commit: true,
                }],
                inputs: Default::default(),
            },
        ),
        step(
            1,
            P::PerformScript {
                script: Some(1),
                parameter: calc("Lines::Of"),
            },
        ),
    ];
    let script = |id: u32, name: &str, steps: Vec<Step>| Script {
        id,
        name: name.into(),
        steps,
        ..Script::default()
    };
    let all = [script(1, "Add up", add_up), script(2, "Ask", ask)];
    let file = fmp12::File::from_bytes(b).unwrap();
    fmp12::scripts_save::save_scripts(&file, &all).unwrap()
}

/// Calculation `f` not evaluated when its fields are empty, as FileMaker's
/// dialog makes one.
fn usual(mut f: FieldSpec) -> FieldSpec {
    if let FieldType::Calculated { skip_empty, .. } = &mut f.field_type {
        *skip_empty = true;
    }
    f
}

/// « Kit »: tables Items and Lines, related; fields of every kind; two
/// scripts; a layout with a line, a button, a portal and a text.
fn kit() -> App {
    let b = fmp12::schema_edit::new_file("Items").unwrap();
    let file = fmp12::File::from_bytes(b).unwrap();
    let mut ed = fmp12::schema_edit::Editor::open(&file).unwrap();
    let names = ed.names();
    let (t, occ) = (names.tables[0].id, names.occurrences[0].id);
    let price = ed
        .add_field(t, &FieldSpec::new("Price", DataType::Number))
        .unwrap();
    let key = FieldSpec {
        auto_enter: AutoEnter {
            serial: Some("100".into()),
            serial_increment: 5,
            prohibit_modification: true,
            ..AutoEnter::default()
        },
        ..FieldSpec::new("Key", DataType::Number)
    };
    let key = ed.add_field(t, &key).unwrap();
    let vat = usual(FieldSpec::calculated(
        "Gross",
        DataType::Number,
        "Price * 1.5",
    ));
    ed.add_field(t, &vat).unwrap();
    let code = FieldSpec {
        comment: "a code".into(),
        auto_enter: AutoEnter {
            calculation: Some("Left ( Price ; 2 )".into()),
            replace_existing: true,
            ..AutoEnter::default()
        },
        validation: ValidationSpec {
            not_empty: true,
            unique: true,
            always: true,
            allow_override: false,
            range: Some(("a".into(), "f".into())),
            max_chars: Some(7),
            ..ValidationSpec::default()
        },
        ..FieldSpec::new("Code", DataType::Text)
    };
    ed.add_field(t, &code).unwrap();
    let shared = FieldSpec {
        storage: Storage {
            global: true,
            repetitions: 3,
            ..Storage::default()
        },
        ..FieldSpec::new("Shared", DataType::Text)
    };
    ed.add_field(t, &shared).unwrap();
    let made = FieldSpec {
        auto_enter: AutoEnter {
            stamp: Some(AutoStamp::CreationDate),
            ..AutoEnter::default()
        },
        ..FieldSpec::new("Made", DataType::Date)
    };
    ed.add_field(t, &made).unwrap();
    let (lines, line_occ, _) = ed.add_table("Lines").unwrap();
    let of = ed
        .add_field(lines, &FieldSpec::new("Of", DataType::Number))
        .unwrap();
    let total = usual(FieldSpec::calculated("Twice", DataType::Number, "Of * 2"));
    ed.add_field(lines, &total).unwrap();
    ed.add_relationship(&RelationshipSpec::equal(occ, key, line_occ, of))
        .unwrap();
    let mut b = ed.finish().unwrap();

    let a = app_of("Kit", b.clone());
    b = with_scripts(&a, b, price, lines);
    let st = fmstore::update::Layout::default();
    let scripts = fmstore::scripts::read_scripts(&b).unwrap();
    let script = scripts.values().find(|s| s.name == "Add up").unwrap();
    let action = fmstore::scripts::perform_script(script.id, None);
    let l = *layouts::read_layouts(&b).unwrap().keys().next().unwrap();
    let at = |top: f64, left: f64, bottom: f64, right: f64| Bounds {
        top,
        left,
        bottom,
        right,
    };
    let store = |b: &[u8], name: &str| {
        let all = fmstore::tables::read_catalog(b, &fmstore::tables::OCCURRENCES).unwrap();
        *all.entries.iter().find(|e| e.1.name == name).unwrap().0
    };
    let line_occ = store(&b, "Lines");
    let mut add =
        |o: NewObject, place: Place| layouts::add_object(&mut b, l, o, place, WHO, st).unwrap();
    let line = layouts::shape_record(at(10.0, 10.0, 11.0, 200.0), layouts::OBJ_LINE);
    add(line.into(), Place::Auto);
    let button = layouts::button_record(at(20.0, 10.0, 40.0, 90.0), &action, Some("Go"));
    add(button.unwrap(), Place::Auto);
    let text = NewObject {
        text: Some("Hello".into()),
        ..layouts::text_record(at(20.0, 120.0, 40.0, 190.0)).into()
    };
    add(text, Place::Auto);
    let portal = layouts::portal_record(at(50.0, 10.0, 90.0, 200.0), line_occ, 1, 2.0, 0);
    let portal = add(portal.into(), Place::Auto);
    let field = fmstore::scripts::FieldRef {
        occurrence: line_occ,
        field: of,
    };
    let cell = layouts::field_record(at(52.0, 12.0, 66.0, 90.0), field, 0, None);
    add(cell.into(), Place::Portal(portal));
    app_of("Kit", b)
}

/// The package `a` makes.
fn package(a: &mut App, key: &str) -> Files {
    let tmp = std::env::temp_dir().join(format!("bc_addon_{key}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    a.create_addon_in(&tmp, &mut RealFs);
    let all = addons_ui::packages(&tmp, &RealFs);
    let _ = std::fs::remove_dir_all(&tmp);
    assert_eq!(all.len(), 1, "{:?} {:?}", a.messages, a.error);
    all.into_iter().next().unwrap().1
}

/// The fields of `table`, in order.
fn specs(a: &App, table: &str) -> Vec<FieldSpec> {
    let file = fmp12::File::from_bytes(bytes(a)).unwrap();
    let ed = fmp12::schema_edit::Editor::open(&file).unwrap();
    let names = ed.names();
    let t = names.tables.iter().find(|t| t.name == table).unwrap();
    let fields = fmstore::fields::read_fields(file.bytes(), t.id).unwrap();
    (fields.order.values())
        .map(|f| ed.field_spec(t.id, *f).unwrap())
        .collect()
}

/// The steps of script `name`, as the Script Workspace shows them.
fn steps(a: &App, name: &str) -> Vec<String> {
    let scripts = &a.engine.as_ref().unwrap().scripts;
    let names = script::text::Names {
        db: &a.doc.as_ref().unwrap().db,
        scripts,
    };
    let s = scripts.iter().find(|s| s.name == name).unwrap();
    (s.steps.iter())
        // The decimal mark is the computer's.
        .map(|s| script::text::step_text_in(s, &names, false).replace(",5", ".5"))
        .collect()
}

/// The file's tables, occurrences, layouts and scripts.
fn names(a: &App) -> [Vec<String>; 4] {
    let d = a.doc.as_ref().unwrap();
    [
        d.db.tables.iter().map(|t| t.name.clone()).collect(),
        d.db.occurrences.iter().map(|o| o.name.clone()).collect(),
        d.layouts.iter().map(|l| l.name.clone()).collect(),
        d.db.scripts.iter().map(|s| s.1.clone()).collect(),
    ]
}

fn two(s: &str) -> String {
    s.replace("Items", "Items 2")
}

/// Every option of the fields, the steps and the layout's objects are the
/// package's source's after an install, on a computer with a decimal comma
/// too; the scripts are still there, signed, after the file is saved.
#[test]
fn a_package_keeps_what_its_source_has() {
    let mut src = kit();
    let files = package(&mut src, "keeps");
    let want: Vec<Vec<FieldSpec>> = ["Items", "Lines"].map(|t| specs(&src, t)).into();
    let want_steps = ["Add up", "Ask"].map(|s| steps(&src, s));
    assert!(want_steps[0][1].contains(".5"), "{want_steps:?}");
    for fr in [false, true] {
        // The French interface, on a computer that writes `1,5`.
        crate::i18n::set_french(Some(fr));
        calc::functions::set_use_system_formats(false);
        let mut a = plain("Target", "Items");
        let locale = &mut a.doc.as_mut().unwrap().db.locale;
        (locale.decimal, locale.list_separator) = if fr { (',', ';') } else { ('.', ',') };
        let i = a.install_addon(&files).unwrap();
        let skipped = &a.addons.installed[i].m.skipped;
        assert_eq!(*skipped, Vec::<String>::new());
        for (t, want) in ["Items 2", "Lines"].iter().zip(&want) {
            let mut got = specs(&a, t);
            for (g, w) in got.iter_mut().zip(want) {
                // The occurrence a calculation is evaluated from has a
                // number of its own.
                if let (
                    FieldType::Calculated { context, .. },
                    FieldType::Calculated { context: w, .. },
                ) = (&mut g.field_type, &w.field_type)
                {
                    *context = *w;
                }
            }
            assert_eq!(got, *want);
        }
        let want = want_steps.clone().map(|s| {
            two(&s.join(
                "
",
            ))
        });
        let all = |a: &App| {
            ["Add up", "Ask"].map(|s| {
                steps(a, s).join(
                    "
",
                )
            })
        };
        assert_eq!(all(&a), want);

        // Saved and opened again.
        a.dirty = true;
        let b = bytes(&a);
        let file = fmp12::File::from_bytes(b.clone()).unwrap();
        assert_eq!(fmp12::scripts_save::resign(&file).unwrap(), b);
        let again = app_of("Again", b);
        assert_eq!(all(&again), want);
        let d = again.doc.as_ref().unwrap();
        let l = d.layouts.iter().find(|l| l.name == "Items 2").unwrap();
        let mut kinds: Vec<u64> = l.objects.iter().map(|o| o.kind).collect();
        kinds.sort_unstable();
        let from = &src.doc.as_ref().unwrap().layouts[0];
        let mut had: Vec<u64> = from.objects.iter().map(|o| o.kind).collect();
        had.sort_unstable();
        assert_eq!(kinds, had);
        let button = l.objects.iter().find_map(|o| o.button.as_ref()).unwrap();
        let add_up = again.engine.as_ref().unwrap().scripts.iter();
        let add_up = add_up.clone().find(|s| s.name == "Add up").unwrap().id;
        assert!(format!("{button:?}").contains(&format!("{add_up}")));
        let portal = l.objects.iter().find(|o| o.portal.is_some()).unwrap();
        assert!(l.objects.iter().any(|o| o.parent == Some(portal.id)));
    }
}

/// Making a package says what of the file it has no place for, and not what
/// it holds.
#[test]
fn what_a_package_cannot_hold_is_said() {
    crate::i18n::set_french(Some(false));
    let mut a = kit();
    let d = a.doc.as_mut().unwrap();
    let t = d.db.tables[0].id;
    d.db.edit_schema(&mut d.file, |ed| {
        let f = FieldSpec::calculated("Always", DataType::Number, "Price + 1");
        ed.add_field(t, &f)?;
        ed.add_field(t, &FieldSpec::calculated("Fixed", DataType::Number, "1"))
    })
    .unwrap();
    package(&mut a, "part");
    let said = a.error.unwrap();
    let lines: Vec<&str> = said.lines().skip(1).collect();
    assert_eq!(
        lines,
        [
            "field Items::Always: evaluated even when its fields are empty",
            "layout Items: Button 2: label",
        ]
    );
}

/// Without the add-on the file is as it was: nothing more, nothing less.
#[test]
fn uninstalled_the_file_is_as_before() {
    crate::i18n::set_french(Some(false));
    let files = package(&mut kit(), "back");
    let mut a = plain("Target", "Items");
    let before = names(&a);
    let i = a.install_addon(&files).unwrap();
    assert_ne!(names(&a), before);
    a.uninstall_addon(i, true).unwrap();
    assert_eq!(names(&a), before);
    assert_eq!(names(&app_of("Again", bytes(&a))), before);
    // The box unchecked: the tables, their records and occurrences stay.
    let i = a.install_addon(&files).unwrap();
    let t = a.addons.installed[i].m.tables[0].0;
    let d = a.doc.as_mut().unwrap();
    d.db.new_record(fmp12::store_id(t)).unwrap();
    a.uninstall_addon(i, false).unwrap();
    let [tables, occs, layouts, scripts] = names(&a);
    assert_eq!(tables, ["Items", "Items 2", "Lines"]);
    assert_eq!(occs, ["Items", "Items 2", "Lines"]);
    assert_eq!((layouts, scripts), (before[2].clone(), before[3].clone()));
    let d = a.doc.as_ref().unwrap();
    assert_eq!(d.db.table(fmp12::store_id(t)).unwrap().records.len(), 1);
}

/// The number of a script of the add-on's that was deleted, given again to
/// one of the user's, does not make it the add-on's.
#[test]
fn a_number_given_again_is_the_users() {
    let files = package(&mut kit(), "again");
    let mut a = plain("Target", "Items");
    let i = a.install_addon(&files).unwrap();
    let list = &mut a.engine.as_mut().unwrap().scripts;
    let last = list.pop().unwrap();
    let b = bytes(&a);
    let file = fmp12::File::from_bytes(b).unwrap();
    let mut all = fmp12::scripts::scripts(&file).unwrap();
    all.push(fmp12::scripts::Script {
        id: last.id,
        name: "Mine".into(),
        ..Default::default()
    });
    let b = fmp12::scripts_save::save_scripts(&file, &all).unwrap();
    a.reload_all(&fmp12::File::from_bytes(b).unwrap()).unwrap();
    a.uninstall_addon(i, true).unwrap();
    assert_eq!(names(&a)[3], ["Mine"]);
}

/// An uninstall that would break something of the user's is refused, says
/// what, and changes nothing.
#[test]
fn an_add_on_in_use_is_not_uninstalled() {
    crate::i18n::set_french(Some(false));
    let files = package(&mut kit(), "used");
    let refused = |change: &dyn Fn(&mut App), what: &str| {
        let mut a = plain("Target", "Items");
        let i = a.install_addon(&files).unwrap();
        change(&mut a);
        let now = names(&a);
        let e = a.uninstall_addon(i, true).unwrap_err();
        assert!(e.contains(what), "{e}");
        assert_eq!(names(&a), now);
        assert_eq!(a.addons.installed.len(), 1);
    };
    let edit = |a: &mut App, f: &dyn Fn(&mut fmp12::schema_edit::Editor)| {
        let d = a.doc.as_mut().unwrap();
        d.db.edit_schema(&mut d.file, |ed| {
            f(ed);
            Ok(())
        })
        .unwrap();
        crate::design::reload_layouts(d);
    };
    let table = |ed: &fmp12::schema_edit::Editor, n: &str| {
        let names = ed.names();
        let t = names.tables.iter().find(|t| t.name == n).unwrap().id;
        let o = names.occurrences.iter().find(|o| o.name == n).unwrap().id;
        (t, o)
    };
    // An occurrence of its table.
    refused(
        &|a| {
            edit(a, &|ed| {
                let t = table(ed, "Lines").0;
                ed.add_occurrence(t, "My lines").unwrap();
            })
        },
        "My lines",
    );
    // A formula.
    refused(
        &|a| {
            edit(a, &|ed| {
                let t = table(ed, "Items").0;
                let f = FieldSpec::calculated("Uses", DataType::Number, "Lines::Of + 1");
                ed.add_field(t, &f).unwrap();
            })
        },
        "Field Uses",
    );
    // A script that calls its script, and one the file opens with.
    refused(
        &|a| {
            let mut b = bytes(a);
            let st = fmstore::update::Layout::default();
            let id = (fmstore::scripts::read_scripts(&b).unwrap().values())
                .find(|s| s.name == "Add up")
                .unwrap()
                .id;
            let def = fmstore::scripts::ScriptDef {
                name: "Mine".into(),
                in_menu: true,
                full_access: false,
                steps: vec![fmstore::scripts::perform_script(id, None)],
            };
            fmstore::scripts::create_script(&mut b, &def, None, WHO, st).unwrap();
            let o = fmstore::file_options::FileOptions {
                on_first_window_open: Some(id),
                ..Default::default()
            };
            fmstore::file_options::write_file_options(&mut b, &o, st).unwrap();
            let installed = std::mem::take(&mut a.addons.installed);
            *a = app_of("Target", b);
            a.addons.installed = installed;
        },
        "Script Mine: Add up",
    );
}

/// What the user changed in the add-on's objects does not stop an
/// uninstall, and the question says it goes.
#[test]
fn the_question_says_what_else_goes() {
    crate::i18n::set_french(Some(false));
    let tmp = std::env::temp_dir().join(format!("bc_addon_ask_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    kit().create_addon_in(&tmp, &mut RealFs);
    let files = addons_ui::packages(&tmp, &RealFs).remove(0).1;
    let mut a = plain("Target", "Items");
    a.install_addon(&files).unwrap();
    let t = fmp12::store_id(a.addons.installed[0].m.tables[0].0);
    let d = a.doc.as_mut().unwrap();
    d.db.edit_schema(&mut d.file, |ed| {
        ed.add_field(t, &FieldSpec::new("Extra", DataType::Text))
    })
    .unwrap();
    for _ in 0..3 {
        d.db.new_record(t).unwrap();
    }
    a.open_addons_in(tmp.clone());
    let mut h = crate::ui_tests::harness_for(a);
    h.run_steps(3);
    // The package's own texts and lists.
    let tile = |h: &egui_kittest::Harness<'static, App>, n: usize| {
        let all: Vec<_> = h
            .get_all_by_role_and_label(egui::accesskit::Role::Tab, "Kit")
            .collect();
        all[n].click();
    };
    tile(&h, 0);
    h.run_steps(3);
    assert!(h.query_by_label("Items\nLines").is_some());
    assert!(
        h.query_by_label(
            "Add up
Ask"
        )
        .is_some()
    );
    tile(&h, 1);
    h.run_steps(3);
    assert!(h.query_by_label("Items 2\nLines").is_some());
    h.get_by_label("Uninstall Add-on").click();
    h.run_steps(3);
    assert!(
        h.query_by_label_contains("found in the table \"Items\"")
            .is_some()
    );
    let also = h.query_by_label_contains("3 record(s)").is_some();
    assert!(also && h.query_by_label_contains("Field Extra").is_some());
    h.get_all_by_label("Uninstall Add-on")
        .last()
        .unwrap()
        .click();
    h.run_steps(3);
    let a = h.state();
    assert!(a.addons.installed.is_empty(), "{:?}", a.error);
    assert_eq!(names(a)[0], ["Items"]);
    let _ = std::fs::remove_dir_all(&tmp);
}

/// A package comes from anyone: its values are bounded, its script has no
/// full access, and what is not known is left out and said.
#[test]
fn a_hostile_package_is_bounded() {
    crate::i18n::set_french(Some(false));
    let files = package(&mut kit(), "hostile");
    let whole = String::from_utf8(files["template.xml"].clone()).unwrap();
    let edited = |from: &str, to: &str| {
        assert!(whole.contains(from), "{from}");
        let mut f = files.clone();
        f.insert("template.xml".into(), whole.replace(from, to).into_bytes());
        f
    };
    let full = edited("runwithfullaccess=\"False\"", "runwithfullaccess=\"True\"");
    let mut a = plain("Target", "Items");
    let i = a.install_addon(&full).unwrap();
    let said = &a.addons.installed[i].m.skipped;
    let full = ["Add up", "Ask"].map(|s| format!("script {s}: its full access privileges"));
    assert_eq!(*said, full);
    assert!(!fmstore::scripts::any_full_access(&bytes(&a)).unwrap());
    // A step that decides what runs, lost: none of its script runs.
    let f = edited("id=\"68\"", "id=\"9999\"");
    let mut a = plain("Target", "Items");
    a.install_addon(&f).unwrap();
    let e = a.engine.as_ref().unwrap();
    assert!(e.scripts[0].steps.iter().all(|s| !s.enabled));
    for (from, to) in [
        ("maxRepetitions=\"3\"", "maxRepetitions=\"4000000000\""),
        ("top=\"20\"", "top=\"NaN\""),
        ("right=\"200\"", "right=\"1e300\""),
        ("width=\"", "width=\"-1e99"),
    ] {
        if !whole.contains(from) {
            continue;
        }
        let mut a = plain("Target", "Items");
        let before = names(&a);
        match a.install_addon(&edited(from, to)) {
            Ok(_) => assert_ne!(names(&app_of("Again", bytes(&a))), before),
            Err(_) => assert_eq!(names(&a), before),
        }
    }
    // Cut short, or nested without end: refused, the file as it was.
    let deep = "<a>".repeat(100_000);
    for bad in [&whole[..whole.len() / 2], deep.as_str()] {
        let mut f = files.clone();
        f.insert("template.xml".into(), bad.as_bytes().to_vec());
        let mut a = plain("Target", "Items");
        let before = bytes(&a);
        assert!(a.install_addon(&f).is_err());
        assert_eq!(bytes(&a), before);
    }
}

/// An add-on cannot go in while the Script Workspace holds changes: its
/// list would replace the file's.
#[test]
fn unsaved_scripts_come_first() {
    let files = package(&mut kit(), "dirty");
    let mut a = plain("Target", "Items");
    a.workspace.dirty = true;
    assert!(a.install_addon(&files).is_err());
    a.workspace.dirty = false;
    assert!(a.install_addon(&files).is_ok());
}

/// The tiles scroll when the folder has more packages than fit.
#[test]
fn many_packages_scroll() {
    crate::i18n::set_french(Some(false));
    let tmp = std::env::temp_dir().join(format!("bc_addon_many_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    for i in 0..24 {
        plain(&format!("Kit {i:02}"), "T").create_addon_in(&tmp, &mut RealFs);
    }
    let mut a = plain("Target", "Items");
    a.open_addons_in(tmp.clone());
    let _ = std::fs::remove_dir_all(&tmp);
    let mut h = crate::ui_tests::harness_for(a);
    h.run_steps(3);
    let top = |h: &egui_kittest::Harness<'static, App>| {
        let tab = egui::accesskit::Role::Tab;
        h.get_by_role_and_label(tab, "Kit 00").rect().top()
    };
    let (before, over) = (top(&h), h.get_by_label("Choose").rect().top());
    let last = h.get_by_role_and_label(egui::accesskit::Role::Tab, "Kit 23");
    assert!(last.rect().top() > over);
    let at = h
        .get_by_role_and_label(egui::accesskit::Role::Tab, "Kit 00")
        .rect()
        .center();
    h.event(egui::Event::PointerMoved(at));
    h.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, -400.0),
        modifiers: egui::Modifiers::NONE,
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
    });
    h.run_steps(20);
    assert!(top(&h) < before);
}
