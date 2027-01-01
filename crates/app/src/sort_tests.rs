//! Sorts by a related field: the sub-summary bands, the Sort dialog and
//! snapshot links know it from the layout's field of the same number.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use engine::SortedBy;
use fmp12::graph::SortKey;
use fmp12::layouts::{Bounds, LayoutObject, Part, kind, part};
use fmp12::scripts::{FieldRef, SortOrder, Step, StepParams, id};

use super::*;
use crate::entry_tests::run;
use crate::ui_tests::{restrict, shop_app};

/// The shop's invoices of Ada, Bob, Ada, Bob, each another own
/// `ClientName`, under a leading sub-summary by Clients::Name.
/// With the occurrence of Clients, and the number Clients::Name and
/// Invoices::ClientName share.
fn report() -> (App, u32, u32) {
    let mut app = shop_app();
    let occ = app.occ().unwrap();
    let d = app.doc.as_mut().unwrap();
    let t = d.db.tables.iter().find(|t| t.name == "Invoices").unwrap();
    let of = |n: &str| t.field_by_name(n).unwrap().id;
    let (i, cid, own, size) = (t.id, of("ClientId"), of("ClientName"), of("Size"));
    let c = d.db.occurrences.iter().find(|o| o.name == "Clients");
    let c = c.unwrap().id;
    let name = d.db.table_of(c).unwrap().field_by_name("Name").unwrap().id;
    assert_eq!(name, own);
    for _ in 0..3 {
        d.db.new_record(i).unwrap();
    }
    for (r, (client, own_name)) in [("1", "z"), ("2", "y"), ("1", "x"), ("2", "w")]
        .into_iter()
        .enumerate()
    {
        let of = [(cid, client.into())];
        d.db.set_values(i, r, &of);
        let of = [(own, own_name.into()), (size, format!("r{r}"))];
        d.db.set_values(i, r, &of);
    }
    let l = &mut d.layouts[app.layout];
    let at = |kind, top| Part {
        kind,
        top,
        height: 24.0,
        ..Default::default()
    };
    let mut sub = at(part::LEADING_SUB_SUMMARY, 0.0);
    sub.break_field = Some((c, name));
    l.parts = vec![sub, at(part::BODY, 24.0)];
    let bounds = |top| Bounds {
        top,
        left: 10.0,
        bottom: top + 20.0,
        right: 110.0,
    };
    l.objects = vec![
        LayoutObject {
            id: 1,
            kind: kind::TEXT,
            bounds: bounds(2.0),
            text: Some("of <<Clients::Name>>".into()),
            ..Default::default()
        },
        LayoutObject {
            id: 2,
            kind: 1,
            bounds: bounds(26.0),
            field: Some((0x104000 | u64::from(occ.0), size.into(), 1)),
            ..Default::default()
        },
    ];
    (app, c, name)
}

/// `app` in List view.
fn listed(app: App) -> Harness<'static, App> {
    let mut h = run(app);
    h.state_mut().view = View::List;
    h.run_steps(2);
    h
}

/// The bands' and rows' texts on screen, from the top.
fn rows(h: &mut Harness<'_, App>) -> String {
    h.run_steps(4);
    let texts = h.output().shapes.iter().filter_map(|c| match &c.shape {
        egui::Shape::Text(t) => Some((t.pos.y, t.galley.text().to_string())),
        _ => None,
    });
    let row = |s: &str| s.len() == 2 && s.starts_with('r');
    let mut all: Vec<_> = texts
        .filter(|t| t.1.starts_with("of ") || row(&t.1))
        .collect();
    all.sort_by(|a, b| a.0.total_cmp(&b.0));
    // (The record's own field may be drawn twice.)
    all.dedup_by(|a, b| a.1 == b.1);
    let all: Vec<_> = all.into_iter().map(|t| t.1).collect();
    all.join(" ")
}

fn script_sort(h: &mut Harness<'_, App>, to: u32, field: u32, order: SortOrder, dialog: bool) {
    let of = FieldRef {
        to,
        field,
        repetition: 1,
    };
    let mut step = Step::new(id::SORT);
    step.params = StepParams::Sort {
        dialog,
        restore: true,
        keys: vec![(of, order).into()],
    };
    h.state_mut().start_run(move |e, x| e.start_step(x, &step));
    h.run_steps(3);
}

/// LAY-12 §2.4: a sub-summary by a related field shows once the records are
/// sorted by it, in the dialog or by a script, in List view and in
/// Preview; not when they are sorted by the layout's field of its number.
#[test]
fn a_sub_summary_by_a_related_field_shows_its_groups() {
    let (app, c, name) = report();
    let own = app.occ().unwrap().0;
    let mut h = listed(app);
    assert_eq!(rows(&mut h), "r0 r1 r2 r3");
    let up = SortOrder::Ascending;
    let by = vec![SortKey::new(c, name, up)];
    h.state_mut().sort_records(by, false, true);
    let grouped = "of Ada r0 r2 of Bob r1 r3";
    assert_eq!(rows(&mut h), grouped, "the dialog's");
    script_sort(&mut h, own, name, up, false);
    assert_eq!(rows(&mut h), "r3 r2 r1 r0", "the own field");
    script_sort(&mut h, c, name, up, false);
    assert_eq!(rows(&mut h), grouped, "a script's");
    h.state_mut().mode = Some(Mode::Preview);
    assert_eq!(rows(&mut h), grouped, "Preview");
    h.state_mut().mode = Some(Mode::Browse);
    script_sort(&mut h, c, name, SortOrder::Descending, false);
    assert_eq!(rows(&mut h), "of Bob r1 r3 of Ada r0 r2");
}

/// FND-04 §2.1: the dialog opens on the order a script gave, the related
/// table's field and its direction with it.
#[test]
fn the_sort_dialog_opens_on_a_scripts_order() {
    let (app, c, name) = report();
    let mut h = listed(app);
    let key = engine::related_key(c, name);
    for dialog in [false, true] {
        script_sort(&mut h, c, name, SortOrder::Descending, dialog);
        assert_eq!(h.state().m5.sort.is_some(), dialog);
        h.state_mut().open_sort(false);
        h.run_steps(3);
        let st = h.state().m5.sort.as_ref().unwrap();
        assert_eq!(st.order, [(key, SortOrder::Descending)]);
        assert!(st.keep);
        h.get_by_label("Clients::Name");
        h.state_mut().m5.sort = None;
        h.run_steps(2);
    }
}

/// FND-04 §2.1: the dialog's menu lists the related tables under their
/// heading; a field picked there sorts the records by it.
#[test]
fn the_sort_dialog_offers_the_related_tables() {
    let (app, c, name) = report();
    let mut h = listed(app);
    h.state_mut().open_sort(false);
    h.run_steps(3);
    let current = |h: &Harness<'_, App>, s: &str| {
        let has = |n: &egui_kittest::Node<'_>| n.value().is_some_and(|v| v.starts_with(s));
        let all: Vec<_> = h.root().query_all(egui_kittest::kittest::by()).collect();
        all.into_iter().find(has).unwrap().rect().center()
    };
    let at = current(&h, browse::t("Current Layout"));
    crate::journey_tests::press(&mut h, at);
    h.run_steps(2);
    h.get_by_label(tr("Related Tables"));
    h.query_all_by_label("Clients").last().unwrap().click();
    h.run_steps(3);
    let source = h.state().m5.sort.as_ref().unwrap().source;
    assert_eq!(source, c);
    h.query_all_by_label("Clients::Name")
        .last()
        .unwrap()
        .click();
    h.run_steps(2);
    h.get_by_label(browse::t("Move")).click();
    h.run_steps(2);
    let sort = h.query_all_by_label(browse::t("Sort")).last();
    sort.unwrap().click();
    assert_eq!(rows(&mut h), "of Ada r0 r2 of Bob r1 r3");
    let app = h.state();
    let by = [SortKey::new(c, name, SortOrder::Ascending)];
    let o = app.occ().unwrap();
    assert_eq!(app.last_sort[&o], SortedBy::all(o.0, &by));
}

/// A snapshot link says the direction and the table of a script's sort,
/// and opens sorted by them.
#[test]
fn a_snapshot_keeps_a_scripts_related_sort() {
    let (mut app, c, name) = report();
    let dir = std::env::temp_dir().join(format!("bc_fmpsl_related_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    app.doc.as_mut().unwrap().path = Some(dir.join("shop.fmp12"));
    let mut h = listed(app);
    script_sort(&mut h, c, name, SortOrder::Descending, false);
    let app = h.state_mut();
    let o = app.occ().unwrap();
    let s = app.snapshot(&[]).unwrap();
    assert!(s.sort[0].descending && s.sort[0].table == "Clients");
    assert_eq!(s.sort[0].table_id, 0x104000 | u64::from(c));
    let link = dir.join("S.fmpsl");
    std::fs::write(&link, s.write()).unwrap();
    app.last_sort.remove(&o);
    app.open_snapshot(&link);
    let by = [SortKey::new(c, name, SortOrder::Descending)];
    assert_eq!(app.last_sort[&o], SortedBy::all(o.0, &by));
    assert_eq!(app.kept_sorts[&o].keys, by);
    assert!(app.kept_sorts[&o].keep);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// SEC-02: an account that may not view the related field reads nothing of
/// it in a band, nor how it parts the rows.
#[test]
fn a_related_field_out_of_sight_heads_no_group() {
    use fmp12::security::{NO_ACCESS, RecordAccess, TableAccess};
    let (mut app, c, name) = report();
    let clients = app.doc.as_ref().unwrap().db.table_of(c).unwrap().id;
    restrict(&mut app, |s| {
        s.records = Some(RecordAccess::ALL);
        let mut a = TableAccess {
            access: RecordAccess::ALL,
            ..Default::default()
        };
        a.fields.insert(name, NO_ACCESS);
        s.tables.insert(clients, a);
    });
    let mut h = listed(app);
    let by = vec![SortKey::new(c, name, SortOrder::Ascending)];
    h.state_mut().sort_records(by, false, true);
    let seen = rows(&mut h);
    assert!(seen.ends_with(" r0 r1 r2 r3"), "{seen}");
    assert_eq!(seen.matches("of ").count(), 1, "{seen}");
    assert!(!seen.contains("Ada") && !seen.contains("Bob"), "{seen}");
}

/// PRN-01 §2.6: several bands follow the sort's order, whatever their place
/// in the layout.
#[test]
fn bands_follow_the_sorts_order() {
    let (mut app, c, name) = report();
    let o = app.occ().unwrap();
    let up = SortOrder::Ascending;
    let keys = vec![SortKey::new(c, name, up), SortKey::new(o.0, name, up)];
    app.sort_records(keys, false, true);
    let d = app.doc.as_ref().unwrap();
    let mut l = d.layouts[app.layout].clone();
    for p in &mut l.parts {
        p.top += 24.0;
    }
    let mut own = l.parts[0].clone();
    (own.top, own.break_field) = (0.0, Some((o.0, name)));
    l.parts.insert(0, own);
    let flow = list_flow(&d.db, &l, &app.found[&o], app.current_sort()).2;
    let parts: Vec<usize> = flow.iter().map(|e| e.0).collect();
    assert_eq!(parts, [1, 0, 2, 0, 2, 1, 0, 2, 0, 2]);
}
