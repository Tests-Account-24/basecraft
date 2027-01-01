//! LAY-12 vectors N01–N06 through `egui_kittest`: the New Layout/Report
//! dialog, the Report assistant, the layout and script it writes (read
//! back from the saved bytes), and the sub-summary bands in List view
//! and Preview after the script ran.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use fmp12::layouts::part;

use super::*;
use crate::design::report::t;
use crate::ui_tests::{harness_for, shot};

/// Table `fnd` with `t` (text) and `n` (number), fields 6 and 7 as in
/// the spec's file; 3 layouts; records
/// in creation order not sorted by `t`. Returns the app, `t` and `n`.
fn fnd_app() -> (App, u32, u32) {
    use fmp12::schema::DataType;
    use fmp12::schema_edit::FieldSpec;
    let mut file = fmp12::File::from_bytes(fmp12::schema_edit::new_file("fnd").unwrap()).unwrap();
    let mut db = engine::Database::load(&file).unwrap();
    let tb = db.tables[0].id;
    let t = db
        .add_field(&mut file, tb, &FieldSpec::new("t", DataType::Text))
        .unwrap();
    let n = db
        .add_field(&mut file, tb, &FieldSpec::new("n", DataType::Number))
        .unwrap();
    let to = db.occurrences[0].id;
    while db.layouts.iter().filter(|l| l.is_layout()).count() < 3 {
        let k = db.layouts.len();
        db.edit_schema(&mut file, |ed| ed.new_layout(to, &format!("L{k}")))
            .unwrap();
    }
    for (a, b) in [
        ("c", "5"),
        ("a", "2"),
        ("c", "15"),
        ("", "7"),
        ("b", "1"),
        ("a", "9"),
    ] {
        let r = db.new_record(tb).unwrap();
        db.set_values(tb, r, &[(t, a.into()), (n, b.into())]);
    }
    let mut app = App::default();
    app.open("fnd".into(), db.save(&file).unwrap());
    (app, t, n)
}

/// Layout mode, then Layouts › New Layout/Report….
fn dialog() -> (Harness<'static, App>, u32, u32) {
    let (app, t, n) = fnd_app();
    (dialog_of(app), t, n)
}

fn dialog_of(app: App) -> Harness<'static, App> {
    let mut h = harness_for(app);
    h.run_steps(3);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::L);
    h.run_steps(3);
    h.get_by_label(tr("Layouts")).click();
    h.run_steps(2);
    h.get_by_label_contains(tr("New Layout/Report…")).click();
    h.run_steps(4);
    h
}

fn click(h: &mut Harness<'_, App>, label: &str) {
    h.get_all_by_label(label)
        .next()
        .unwrap_or_else(|| panic!("no {label}"))
        .click();
    h.run_steps(2);
}

fn enabled(h: &Harness<'_, App>, label: &str) -> bool {
    !h.get_all_by_label(label)
        .next()
        .unwrap_or_else(|| panic!("no {label}"))
        .accesskit_node()
        .is_disabled()
}

/// The list row `name` (the first of that name, the left list's).
fn row(h: &mut Harness<'_, App>, name: &str) {
    h.get_all_by_role(egui::accesskit::Role::ListItem)
        .find(|n| n.accesskit_node().label().as_deref() == Some(name))
        .unwrap_or_else(|| panic!("no row {name}"))
        .click();
    h.run_steps(2);
}

/// Turns the wheel over the list whose row `name` is in view, to its end.
fn wheel(h: &mut Harness<'_, App>, name: &str) {
    let at = h
        .get_all_by_role(egui::accesskit::Role::ListItem)
        .find(|n| n.accesskit_node().label().as_deref() == Some(name))
        .unwrap_or_else(|| panic!("no row {name}"))
        .rect()
        .center();
    h.event(egui::Event::PointerMoved(at));
    h.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, -2000.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
        modifiers: egui::Modifiers::NONE,
    });
    h.run_steps(20);
}

/// Picks `item` in the pop-up list that shows `now`.
fn choose(h: &mut Harness<'_, App>, now: &str, item: &str) {
    h.get_all_by_role(egui::accesskit::Role::ComboBox)
        .find(|n| n.accesskit_node().value().unwrap_or_default() == now)
        .unwrap_or_else(|| panic!("no list showing {now:?}"))
        .click();
    h.run_steps(2);
    h.get_all_by_label(item)
        .last()
        .unwrap_or_else(|| panic!("no {item}"))
        .click();
    h.run_steps(2);
}

/// The texts Preview prints on its page, row by row, left to right.
fn printed(h: &Harness<'_, App>) -> Vec<String> {
    let mut v: Vec<(egui::Rect, String)> = h
        .get_all_by_role(egui::accesskit::Role::GenericContainer)
        .filter_map(|n| {
            let s = n.accesskit_node().value()?;
            Some((n.rect(), s))
        })
        .collect();
    v.sort_by(|a, b| a.0.top().total_cmp(&b.0.top()));
    // A label and its value are not at quite the same height.
    for row in v.chunk_by_mut(|a, b| b.0.top() - a.0.top() < 8.0) {
        row.sort_by(|a, b| a.0.left().total_cmp(&b.0.left()));
    }
    v.into_iter().map(|x| x.1).collect()
}

/// Replaces the text of the text box labelled `label` with `text`.
fn type_in(h: &mut Harness<'_, App>, label: &str, text: &str) {
    h.get_all_by_role(egui::accesskit::Role::TextInput)
        .find(|n| n.accesskit_node().label().as_deref() == Some(label))
        .unwrap_or_else(|| panic!("no box {label}"))
        .click();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.event(egui::Event::Text(text.into()));
    h.run_steps(2);
}

fn name_box(h: &Harness<'_, App>) -> String {
    h.get_all_by_role(egui::accesskit::Role::TextInput)
        .find(|n| n.accesskit_node().label().as_deref() == Some(tr("Layout Name")))
        .and_then(|n| n.accesskit_node().value())
        .unwrap_or_default()
}

const TYPES: [&str; 8] = [
    "Form",
    "List",
    "Table",
    "Report",
    "Labels",
    "Vertical Labels",
    "Envelopes",
    "Report",
];

/// N01–N03: the name « Modèle n°4 » (3 layouts), no device and no type
/// at first; the printer's four types with Continue greyed until one is
/// picked; the computer's four with Finish enabled.
#[test]
fn n01_n03_dialog() {
    let (mut h, ..) = dialog();
    let fr = crate::i18n::french();
    assert_eq!(name_box(&h), if fr { "Modèle n°4" } else { "Layout #4" });
    for s in TYPES {
        assert!(
            h.query_by_label(t(s)).is_none(),
            "{s} shown before a device"
        );
    }
    shot(&mut h, "lay12_n01");
    // N02.
    click(&mut h, tr("Printer"));
    for s in &TYPES[4..] {
        assert!(h.query_by_label(t(s)).is_some(), "{s}");
    }
    assert!(h.query_by_label(t("Form")).is_none());
    assert!(!enabled(&h, t("Continue")));
    click(&mut h, t("Labels"));
    assert!(enabled(&h, t("Continue")));
    shot(&mut h, "lay12_n02");
    // N03.
    click(&mut h, tr("Computer"));
    for s in &TYPES[..4] {
        assert!(h.query_by_label(t(s)).is_some(), "{s}");
    }
    assert!(h.query_by_label(t("Continue")).is_none());
    assert!(enabled(&h, tr("Finish")));
    shot(&mut h, "lay12_n03");
}

/// N04: Computer › Report › Finish, then Next on each of the eight
/// screens: the last Next creates « Modèle n°4 », empty, in Layout mode.
#[test]
fn n04_next_through_eight_screens() {
    let (mut h, ..) = dialog();
    let before = h.state().doc.as_ref().unwrap().layouts.len();
    click(&mut h, tr("Computer"));
    click(&mut h, t("Report"));
    click(&mut h, tr("Finish"));
    let titles = [
        "Include subtotals and grand totals",
        "Specify Fields",
        "Organize Records by Category",
        "Sort Records",
        "Subtotals",
        "Grand Totals",
        "Header and Footer Information",
        "Create a Script for this Report",
    ];
    for (i, s) in titles.iter().enumerate() {
        assert!(h.query_by_label(t(s)).is_some(), "screen {}: {s}", i + 1);
        assert_eq!(enabled(&h, t("< Back")), i > 0);
        shot(&mut h, &format!("lay12_n04_{}", i + 1));
        click(&mut h, t("Next >"));
    }
    h.run_steps(3);
    let d = h.state().doc.as_ref().unwrap();
    assert_eq!(d.layouts.len(), before + 1);
    let fr = crate::i18n::french();
    let l = &h.state().designer.as_ref().unwrap().layout;
    assert_eq!(l.name, if fr { "Modèle n°4" } else { "Layout #4" });
    assert!(l.objects.is_empty());
    let kinds: Vec<u64> = l.parts.iter().map(|p| p.kind).collect();
    assert_eq!(kinds, [part::HEADER, part::BODY]);
    assert_eq!(h.state().mode(), Mode::Layout);
}

/// N05 and N06: the run of §2.3 (R1 on t and n, category t, then n
/// descending, the date top left, script RS1): the layout's parts and
/// objects and the script's steps read back from the saved bytes; RS1
/// from the Scripts menu sorts, and List view and Preview show a band
/// before each group of t.
#[test]
fn n05_n06_report_and_script() {
    let (mut h, t_id, n_id) = dialog();
    type_in(&mut h, tr("Layout Name"), "R1");
    click(&mut h, tr("Computer"));
    click(&mut h, t("Report"));
    click(&mut h, tr("Finish"));
    click(&mut h, t("Next >"));
    // Screen 2: t and n.
    row(&mut h, "t");
    click(&mut h, t("Move"));
    row(&mut h, "n");
    click(&mut h, t("Move"));
    shot(&mut h, "lay12_n05_fields");
    click(&mut h, t("Next >"));
    // Screen 3: category t.
    row(&mut h, "t");
    click(&mut h, t("Move"));
    click(&mut h, t("Next >"));
    // Screen 4: t locked, then n descending.
    click(&mut h, t("Descending order"));
    row(&mut h, "n");
    click(&mut h, t("Move"));
    shot(&mut h, "lay12_n05_sort");
    for _ in 0..3 {
        click(&mut h, t("Next >"));
    }
    // Screen 7: the date top left.
    h.get_all_by_role(egui::accesskit::Role::ComboBox)
        .find(|n| n.accesskit_node().value().as_deref() == Some(t("None")))
        .unwrap()
        .click();
    h.run_steps(2);
    click(&mut h, t("Current Date"));
    click(&mut h, t("Next >"));
    // Screen 8: the script RS1, its name first the layout's.
    click(&mut h, t("Create a script"));
    type_in(&mut h, t("Script name"), "RS1");
    shot(&mut h, "lay12_n05_script");
    click(&mut h, t("Next >"));
    h.run_steps(3);
    // Finishing did not run the script: still Layout mode, on R1.
    assert_eq!(h.state().mode(), Mode::Layout);
    assert_eq!(h.state().designer.as_ref().unwrap().layout.name, "R1");
    shot(&mut h, "lay12_n05_layout");

    // The layout and script as File › Save writes them.
    let d = h.state().doc.as_ref().unwrap();
    let to = (d.layouts[0].table_occurrence & 0xFFF) as u32;
    let bytes = crate::saved_bytes(d, None).unwrap();
    let file = fmp12::File::from_bytes(bytes.clone()).unwrap();
    let back = fmp12::layouts::layouts(&file).unwrap();
    let l = back.iter().find(|l| l.name == "R1").unwrap();
    let parts: Vec<(u64, f64, f64)> = l.parts.iter().map(|p| (p.kind, p.top, p.height)).collect();
    assert_eq!(
        parts,
        [
            (part::HEADER, 0.0, 110.0),
            (part::LEADING_SUB_SUMMARY, 110.0, 48.0),
            (part::BODY, 158.0, 44.0)
        ]
    );
    assert_eq!(l.parts[1].break_field, Some((to, t_id)));
    assert_eq!(l.default_view(), 1);
    assert_eq!(l.objects.len(), 6);
    let at = |top: f64, left: f64| {
        l.objects
            .iter()
            .find(|o| o.bounds.top == top && o.bounds.left == left)
            .unwrap_or_else(|| panic!("nothing at ({top}, {left})"))
    };
    let class = |o: &fmp12::layouts::LayoutObject| {
        fmp12::theme::ObjectStyle::parse(&o.style_raw).object_type
    };
    let date = at(20.0, 20.0);
    assert_eq!(date.text.as_deref(), Some("{{1002}}"));
    assert_eq!((date.bounds.bottom, date.bounds.right), (42.0, 170.0));
    assert_eq!(at(42.0, 141.0).text.as_deref(), Some("t"));
    assert_eq!(at(42.0, 262.0).text.as_deref(), Some("n"));
    let sub = at(121.0, 20.0);
    assert_eq!(sub.field.map(|f| f.1 as u32), Some(t_id));
    assert_eq!((sub.bounds.bottom, sub.bounds.right), (153.0, 140.0));
    assert_eq!(class(sub), 70);
    for (left, f) in [(141.0, t_id), (262.0, n_id)] {
        let o = at(169.0, left);
        assert_eq!(o.field.map(|f| f.1 as u32), Some(f));
        assert_eq!(class(o), 61);
    }
    let fields: Vec<u64> = l
        .objects
        .iter()
        .filter(|o| o.field.is_some())
        .map(|o| o.id)
        .collect();
    let mut tab = l.tab_order.clone();
    tab.sort_unstable();
    let mut want = fields.clone();
    want.sort_unstable();
    assert_eq!(tab, want);
    let scripts = fmstore::scripts::read_scripts(&bytes).unwrap();
    let rs1 = scripts.values().find(|s| s.name == "RS1").unwrap();
    let codes: Vec<u16> = rs1.steps.iter().map(|s| s.code).collect();
    assert_eq!(codes, [55, 6, 39]);
    let go = &rs1.steps[1];
    assert_eq!(go.reference, Some(fmstore::scripts::ObjRef::Object(l.id)));
    assert_eq!(go.flags, 0x0008);
    let sort = &rs1.steps[2];
    assert_eq!((sort.param, sort.param2, sort.flags), (0, 0x0200, 0x8080));
    // `05/03` key `0A`: the count, then the entries (FND-04 §2.9).
    let mut b = 2u32.to_be_bytes().to_vec();
    for e in sort.sort.as_ref().unwrap() {
        e.encode(&mut b).unwrap();
    }
    let hex: String = b.iter().map(|x| format!("{x:02X}")).collect();
    assert_eq!((t_id, n_id), (6, 7), "the spec's field ids");
    assert_eq!(
        hex,
        "00000002\
         0403D00001020106000102010002010000010000\
         00000000\
         0403D00001020107000102010002010000010001\
         00000000"
    );

    // N06: RS1 from the Scripts menu.
    h.get_by_label(tr("Scripts")).click();
    h.run_steps(2);
    h.get_by_label("RS1").click();
    h.run_steps(6);
    assert_eq!(h.state().mode(), Mode::Browse);
    let app = h.state();
    assert_eq!(app.view, View::List);
    let sort = app.current_sort();
    let by: Vec<_> = sort.iter().map(engine::SortedBy::own).collect();
    assert_eq!(by, [Some(t_id), Some(n_id)]);
    let d = app.doc.as_ref().unwrap();
    let l = &d.layouts[app.layout];
    assert_eq!(l.name, "R1");
    let tb = app.table().unwrap();
    let found = app.found.get(&app.on(tb)).unwrap().clone();
    let value = |r: usize, f: u32| d.db.value(tb, r, f).to_text();
    // The groups of t, in order: "", a, b, c.
    let ts: Vec<String> = found.iter().map(|r| value(*r, t_id)).collect();
    assert_eq!(ts, ["", "a", "a", "b", "c", "c"]);
    let ns: Vec<String> = found.iter().map(|r| value(*r, n_id)).collect();
    assert_eq!(ns, ["7", "9", "2", "1", "15", "5"]);
    // List view: a band (part 1) before each group's first record.
    let (_, flowed, flow) = list_flow(&d.db, l, &found, sort);
    assert_eq!(flowed, [1]);
    let parts: Vec<(usize, usize)> = flow.iter().map(|e| (e.0, e.1)).collect();
    assert_eq!(
        parts,
        [
            (1, 0),
            (2, 0),
            (1, 1),
            (2, 1),
            (2, 2),
            (1, 3),
            (2, 3),
            (1, 4),
            (2, 4),
            (2, 5)
        ]
    );
    // Its tops follow one another.
    let tops: Vec<f64> = flow.iter().map(|e| e.2).collect();
    assert_eq!(tops[..3], [110.0, 158.0, 202.0]);
    // Before the sort (unsorted): no band.
    let (_, _, flow) = list_flow(&d.db, l, &found, &[]);
    assert!(flow.iter().all(|e| e.0 == 2));
    // Preview: the same bands, page by page (PRN-01's pagination).
    let paper = crate::preview::paper(d.page_setup, l);
    let pages = print::paginate(&d.db, l, &found, app.current_sort(), &paper);
    let bands: Vec<(usize, Option<usize>)> = pages
        .iter()
        .flat_map(|p| p.bands.iter())
        .filter(|b| b.part != 0)
        .map(|b| (b.part, b.record))
        .collect();
    let want: Vec<(usize, Option<usize>)> =
        parts.iter().map(|(p, i)| (*p, Some(found[*i]))).collect();
    assert_eq!(bands, want);
    h.run_steps(3);
    shot(&mut h, "lay12_n06_list");
    h.state_mut().mode = Some(Mode::Preview);
    h.run_steps(3);
    shot(&mut h, "lay12_n06_preview");
}

/// A table with more fields than a list shows at once: the lists of the
/// assistant and of *Rubrique* scroll, and their last field can be picked.
#[test]
fn lists_scroll_to_the_last_field() {
    use fmp12::schema::DataType;
    use fmp12::schema_edit::FieldSpec;
    let (mut app, ..) = fnd_app();
    let d = app.doc.as_mut().unwrap();
    let tb = d.db.tables[0].id;
    let mut last = 0;
    for i in 1..=20 {
        let spec = FieldSpec::new(&format!("f{i:02}"), DataType::Text);
        last = d.db.add_field(&mut d.file, tb, &spec).unwrap();
    }
    let mut h = dialog_of(app);
    click(&mut h, tr("Computer"));
    click(&mut h, t("Report"));
    click(&mut h, tr("Finish"));
    click(&mut h, t("Next >"));
    // Screen 2: the last field, under the list's bottom edge at first.
    wheel(&mut h, "t");
    shot(&mut h, "lay12_scroll_fields");
    row(&mut h, "f20");
    click(&mut h, t("Move"));
    for _ in 0..4 {
        click(&mut h, t("Next >"));
    }
    // Screen 6: *Définir…*, the same field in *Rubrique*.
    assert!(!enabled(&h, t("Add Grand Total")));
    click(&mut h, t("Specify…"));
    wheel(&mut h, "t");
    shot(&mut h, "lay12_scroll_picker");
    row(&mut h, "f20");
    click(&mut h, "OK");
    assert!(enabled(&h, t("Add Grand Total")));
    for _ in 0..3 {
        click(&mut h, t("Next >"));
    }
    h.run_steps(3);
    let l = &h.state().designer.as_ref().unwrap().layout;
    let fields: Vec<u32> = l
        .objects
        .iter()
        .filter_map(|o| o.field.map(|f| f.1 as u32))
        .collect();
    assert_eq!(fields, [last]);
}

/// Screens 5 and 6: the total of n above and below the records of each t,
/// and at both ends of the report: its parts and objects read back from
/// the saved bytes, and what Preview prints once the script has sorted.
#[test]
fn subtotals_and_grand_totals() {
    use fmp12::schema::SummaryOp;
    use fmp12::schema_edit::FieldSpec;
    let (mut app, t_id, n_id) = fnd_app();
    let d = app.doc.as_mut().unwrap();
    let tb = d.db.tables[0].id;
    let spec = FieldSpec::summary("s", SummaryOp::Total, n_id);
    let s_id = d.db.add_field(&mut d.file, tb, &spec).unwrap();
    // Two groups, a (2, 9) and c (5, 15), to fit on a page.
    d.db.delete_records(tb, &[3, 4]);
    let mut h = dialog_of(app);
    type_in(&mut h, tr("Layout Name"), "R2");
    click(&mut h, tr("Computer"));
    click(&mut h, t("Report"));
    click(&mut h, tr("Finish"));
    click(&mut h, t("Next >"));
    for f in ["t", "n"] {
        row(&mut h, f);
        click(&mut h, t("Move"));
    }
    click(&mut h, t("Next >"));
    row(&mut h, "t");
    click(&mut h, t("Move"));
    click(&mut h, t("Next >"));
    click(&mut h, t("Next >"));
    // Screen 5.
    click(&mut h, t("Specify…"));
    row(&mut h, "s");
    click(&mut h, "OK");
    choose(&mut h, "", "t");
    choose(&mut h, t("Above record group"), t("Above and below"));
    click(&mut h, t("Add Subtotal"));
    shot(&mut h, "lay12_subtotals");
    click(&mut h, t("Next >"));
    // Screen 6.
    click(&mut h, t("Specify…"));
    row(&mut h, "s");
    click(&mut h, "OK");
    choose(&mut h, t("End of report"), t("Start and end of report"));
    click(&mut h, t("Add Grand Total"));
    shot(&mut h, "lay12_grand_totals");
    click(&mut h, t("Next >"));
    click(&mut h, t("Next >"));
    click(&mut h, t("Create a script"));
    type_in(&mut h, t("Script name"), "RS2");
    click(&mut h, t("Next >"));
    h.run_steps(3);
    shot(&mut h, "lay12_totals_layout");

    let d = h.state().doc.as_ref().unwrap();
    let to = (d.layouts[0].table_occurrence & 0xFFF) as u32;
    let bytes = crate::saved_bytes(d, None).unwrap();
    let file = fmp12::File::from_bytes(bytes).unwrap();
    let back = fmp12::layouts::layouts(&file).unwrap();
    let l = back.iter().find(|l| l.name == "R2").unwrap();
    let parts: Vec<_> = l
        .parts
        .iter()
        .map(|p| (p.kind, p.top, p.height, p.break_field))
        .collect();
    let by_t = Some((to, t_id));
    assert_eq!(
        parts,
        [
            (part::HEADER, 0.0, 110.0, None),
            (part::LEADING_GRAND_SUMMARY, 110.0, 48.0, None),
            (part::LEADING_SUB_SUMMARY, 158.0, 48.0, by_t),
            (part::BODY, 206.0, 44.0, None),
            (part::TRAILING_SUB_SUMMARY, 250.0, 48.0, by_t),
            (part::TRAILING_GRAND_SUMMARY, 298.0, 48.0, None),
        ]
    );
    // Each object's top, left and right.
    let below = l.objects.iter().filter(|o| o.bounds.top > 110.0);
    let mut objects: Vec<_> = below
        .map(|o| {
            let b = [o.bounds.top, o.bounds.left, o.bounds.right].map(|v| v as i32);
            let field = o.field.map(|f| f.1 as u32);
            (b[0], b[1], b[2], field, o.text.as_deref())
        })
        .collect();
    objects.sort();
    let (t_f, n_f, s_f, label) = (Some(t_id), Some(n_id), Some(s_id), Some("s"));
    assert_eq!(
        objects,
        [
            (121, 141, 261, None, label),
            (121, 315, 382, s_f, None),
            (169, 20, 140, t_f, None),
            (169, 141, 261, None, label),
            (169, 315, 382, s_f, None),
            (217, 141, 261, t_f, None),
            (217, 262, 382, n_f, None),
            (261, 20, 140, t_f, None),
            (261, 141, 261, None, label),
            (261, 315, 382, s_f, None),
            (309, 141, 261, None, label),
            (309, 315, 382, s_f, None),
        ]
    );

    h.get_by_label(tr("Scripts")).click();
    h.run_steps(2);
    h.get_by_label("RS2").click();
    h.run_steps(6);
    shot(&mut h, "lay12_totals_list");
    // LAY-12 §2.5 (R3) in List view: a band before and after each group.
    let app = h.state();
    let l = &app.doc.as_ref().unwrap().layouts[app.layout];
    let found = app.found[&app.occ().unwrap()].clone();
    let sort = app.current_sort();
    let db = &app.doc.as_ref().unwrap().db;
    let entries = |sort: &[engine::SortedBy]| {
        let flow = list_flow(db, l, &found, sort).2;
        flow.iter().map(|e| (e.0, e.1)).collect::<Vec<_>>()
    };
    let group = |i| [(2, i), (3, i), (3, i + 1), (4, i + 1)];
    assert_eq!(entries(sort), [group(0), group(2)].concat());
    assert_eq!(entries(&[]), [0, 1, 2, 3].map(|i| (3, i)), "not sorted");
    let shown = crate::lay02_tests::painted(&h);
    let count = |s: &str| shown.iter().filter(|x| *x == s).count();
    assert_eq!((count("11"), count("20"), count("31")), (2, 2, 2));
    // PRT-D2 R9: the current record prints alone, sorted or not.
    let size = |h: &mut Harness<'_, App>| {
        let c = crate::script_ui::PrintChoice {
            records: crate::script_ui::PrintRecords::Current,
            ..Default::default()
        };
        h.state_mut().layout_pdf(None, &c).unwrap().len()
    };
    let sorted = size(&mut h);
    let o = h.state().occ().unwrap();
    h.state_mut().sorted.insert(o, false);
    let unsorted = size(&mut h);
    assert_eq!(sorted, unsorted);
    h.state_mut().sorted.insert(o, true);
    h.state_mut().mode = Some(Mode::Preview);
    h.run_steps(3);
    shot(&mut h, "lay12_totals_preview");
    let a = ["a", "s", "11", "a", "2", "a", "9", "a", "s", "11"];
    let c = ["c", "s", "20", "c", "5", "c", "15", "c", "s", "20"];
    let want = [&["t", "n", "s", "31"][..], &a, &c, &["s", "31"]].concat();
    assert_eq!(printed(&h), want);
}

/// Claris's help (Specify Subtotals): a total only below the records has a
/// part holding the category field too, and the part above the records
/// keeps the category field alone. Totals of one part keep their order;
/// below the records, the inner category comes first.
#[test]
fn totals_below_the_records() {
    use crate::design::report::{ReportDef, build};
    let def = ReportDef {
        to: 1,
        fields: vec![6, 7],
        categories: vec![6, 7],
        subtotals: vec![(9, 7, 1, false), (8, 7, 1, false), (8, 6, 1, false)],
        grand_totals: vec![(8, 1, false)],
        ..Default::default()
    };
    let mut l = fmp12::layouts::Layout::default();
    let name = |f: u32| f.to_string();
    build(&mut l, &def, name, |_| None, &Default::default());
    let held: Vec<(u64, Vec<u64>)> = l.parts[1..]
        .iter()
        .map(|p| {
            let within = |o: &&fmp12::layouts::LayoutObject| {
                o.bounds.top >= p.top && o.bounds.top < p.top + p.height
            };
            let mut o: Vec<_> = l.objects.iter().filter(within).collect();
            o.sort_by(|a, b| a.bounds.left.total_cmp(&b.bounds.left));
            (p.kind, o.iter().map(|o| o.field.unwrap().1).collect())
        })
        .collect();
    assert_eq!(
        held,
        [
            (part::LEADING_SUB_SUMMARY, vec![6]),
            (part::LEADING_SUB_SUMMARY, vec![7]),
            (part::BODY, vec![6, 7]),
            (part::TRAILING_SUB_SUMMARY, vec![7, 9, 8]),
            (part::TRAILING_SUB_SUMMARY, vec![6, 8]),
            (part::TRAILING_GRAND_SUMMARY, vec![8]),
        ]
    );
}

/// A total is under the column it totals, right edges together. 🔸 The
/// app's own: a second total of a column, and a total of a field that is
/// not one, come after the last column; a label is in the column before
/// its total or, if that one is taken, beside the total.
#[test]
fn totals_under_their_columns() {
    use crate::design::report::{ReportDef, build};
    // 12 and 22 total field 2, 14 field 4 and 19 field 9.
    let end = |f: u32, label: bool| (f, 1, label);
    let def = ReportDef {
        to: 1,
        fields: vec![2, 3, 4],
        categories: vec![1],
        grand_totals: vec![end(14, true), end(12, true), end(22, false), end(19, true)],
        ..Default::default()
    };
    let mut l = fmp12::layouts::Layout::default();
    let name = |f: u32| f.to_string();
    build(&mut l, &def, name, |f| Some(f % 10), &Default::default());
    let p = l.parts.last().unwrap();
    assert_eq!(p.kind, part::TRAILING_GRAND_SUMMARY);
    let within = l.objects.iter().filter(|o| o.bounds.top >= p.top);
    let mut held: Vec<(i32, i32, Option<u64>, Option<&str>)> = within
        .map(|o| {
            let b = [o.bounds.left, o.bounds.right].map(|v| v as i32);
            (b[0], b[1], o.field.map(|f| f.1), o.text.as_deref())
        })
        .collect();
    held.sort();
    assert_eq!(
        held,
        [
            (20, 140, None, Some("12")),
            (194, 261, Some(12), None),
            (262, 382, None, Some("14")),
            (436, 503, Some(14), None),
            (557, 624, Some(22), None),
            (625, 677, None, Some("19")),
            (678, 745, Some(19), None),
        ]
    );
}

/// Screens 5 and 6 are left out, both ways, when screen 1 does not ask
/// for them.
#[test]
fn totals_not_asked_for() {
    let (mut h, ..) = dialog();
    click(&mut h, tr("Computer"));
    click(&mut h, t("Report"));
    click(&mut h, tr("Finish"));
    click(&mut h, t("Include subtotals"));
    click(&mut h, t("Include grand totals"));
    for _ in 0..4 {
        click(&mut h, t("Next >"));
    }
    let title = t("Header and Footer Information");
    assert!(h.query_by_label(title).is_some());
    click(&mut h, t("< Back"));
    assert!(h.query_by_label(t("Sort Records")).is_some());
}

/// VIS-45 §2: the name is selected as the dialog opens, and Enter presses
/// Finish. LAY-12 §2.1: a list has its own parts.
#[test]
fn name_typed_and_enter() {
    let (mut h, ..) = dialog();
    h.event(egui::Event::Text("Liste clients".into()));
    h.run_steps(2);
    click(&mut h, tr("Computer"));
    click(&mut h, t("List"));
    let at = h.get_by_label(tr("Layout Name")).rect().center();
    crate::design_kittests::click_at(&mut h, at);
    h.key_press(egui::Key::Enter);
    h.run_steps(4);
    let l = &h.state().designer.as_ref().unwrap().layout;
    assert_eq!(l.name, "Liste clients");
    let parts: Vec<(u64, f64)> = l.parts.iter().map(|p| (p.kind, p.height)).collect();
    let want = [
        (part::TOP_NAVIGATION, 110.0),
        (part::BODY, 48.0),
        (part::FOOTER, 22.0),
    ];
    assert_eq!(parts, want);
    // Enter at once, on the name proposed.
    let n = h.state().doc.as_ref().unwrap().layouts.len();
    h.get_by_label(tr("Layouts")).click();
    h.run_steps(2);
    h.get_by_label_contains(tr("New Layout/Report…")).click();
    h.run_steps(4);
    h.event(egui::Event::Text("Z".into()));
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    h.run_steps(4);
    assert_eq!(h.state().doc.as_ref().unwrap().layouts.len(), n + 1);
    assert_eq!(h.state().designer.as_ref().unwrap().layout.name, "Z");
}

/// LAY-11 §2.1 (E18): *Other label size*'s four fixed margins.
#[test]
fn fixed_margins_of_a_label() {
    let (mut h, ..) = dialog();
    click(&mut h, tr("Printer"));
    click(&mut h, t("Labels"));
    click(&mut h, tr("Other label size"));
    let box_of = |h: &Harness<'_, App>, n: &str| {
        // (The Inspector has boxes of these names.)
        let y = h.get_by_label(tr("Fixed page margins")).rect().center().y;
        h.get_all_by_role(egui::accesskit::Role::SpinButton)
            .filter(|x| x.accesskit_node().label().as_deref() == Some(n))
            .find(|x| (x.rect().center().y - y).abs() < 40.0)
            .map(|x| (x.rect().center(), x.accesskit_node().is_disabled()))
            .unwrap()
    };
    // (On to start with.)
    click(&mut h, tr("Fixed page margins"));
    assert!(box_of(&h, tr("Top")).1, "greyed while off");
    click(&mut h, tr("Fixed page margins"));
    for n in ["Top", "Left", "Bottom", "Right"] {
        let (at, off) = box_of(&h, tr(n));
        assert!(!off);
        crate::design_kittests::click_at(&mut h, at);
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        h.event(egui::Event::Text("1".into()));
        h.key_press(egui::Key::Tab);
        h.run_steps(2);
    }
    click(&mut h, t("Continue"));
    h.run_steps(3);
    let m = h.state().designer.as_ref().unwrap().layout.margins;
    assert!(m.iter().all(|m| (m - 28.35).abs() < 0.5), "{m:?}");
}
