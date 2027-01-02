//! Windows on tables of tens of thousands of records: a frame's work must
//! not depend on how many there are. Counted in field values read
//! ([`engine::work`]) and data hashes, not in seconds.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use engine::work::reads;
use fmp12::layouts::{Bounds, LayoutObject, Part, part};
use fmp12::schema::{DataType, SummaryOp};
use fmp12::schema_edit::{FieldSpec, RelationshipSpec};
use fmp12::valuelists::Source;

use super::*;
use crate::ui_tests::harness_for;

thread_local!(pub static HASHED: std::cell::Cell<u32> = const { std::cell::Cell::new(0) });

/// The fields (all of table `Big` but `owner`, of `Small`).
#[derive(Clone, Copy)]
struct Ids {
    big: (u32, u32),
    small: (u32, u32),
    name: u32,
    amount: u32,
    total: u32,
    owner: u32,
    list: u32,
}

/// `n` records in `Big` (`Name` r0…, `Amount` 1), `m` in `Small`, all
/// owned by r0; a blank layout of `Big` with one 24 pt body in front.
fn big(n: usize, m: usize) -> (App, Ids) {
    let bytes = fmp12::schema_edit::new_file("Big").unwrap();
    let mut ed =
        fmp12::schema_edit::Editor::open(&fmp12::File::from_bytes(bytes).unwrap()).unwrap();
    let (t, to) = (
        ed.table_id("Big").unwrap(),
        ed.occurrence_id("Big").unwrap(),
    );
    let field = |n: &str, ty| FieldSpec::new(n, ty);
    let name = ed.add_field(t, &field("Name", DataType::Text)).unwrap();
    let amount = ed.add_field(t, &field("Amount", DataType::Number)).unwrap();
    let sum = FieldSpec::summary("Sum", SummaryOp::Total, amount);
    let total = ed.add_field(t, &sum).unwrap();
    let (st, sto, _) = ed.add_table("Small").unwrap();
    let owner = ed.add_field(st, &field("Owner", DataType::Text)).unwrap();
    ed.add_relationship(&RelationshipSpec::equal(to, name, sto, owner))
        .unwrap();
    let source = Source::Field {
        to,
        field: name,
        second: None,
        second_only: false,
        sort_by_second: false,
        related_from: None,
        resort: None,
    };
    let list = ed.add_value_list("Names", &source).unwrap();
    ed.new_layout(to, "Test").unwrap();
    let mut app = App::default();
    app.open("Big".into(), ed.finish().unwrap());
    let d = app.doc.as_mut().unwrap();
    for i in 0..n {
        let tb = d.db.tables.iter_mut().find(|x| x.id == t).unwrap();
        let r = tb.new_record();
        tb.records[r].values = [(name, format!("r{i}")), (amount, "1".into())].into();
    }
    for i in 0..m {
        let tb = d.db.tables.iter_mut().find(|x| x.id == st).unwrap();
        let r = tb.new_record();
        tb.records[r].values = [(owner, if i % 2 == 0 { "r0" } else { "R0" }.into())].into();
    }
    app.layout = d.layouts.iter().position(|l| l.name == "Test").unwrap();
    let l = &mut d.layouts[app.layout];
    l.objects.clear();
    l.parts = vec![Part {
        kind: part::BODY,
        height: 24.0,
        ..Default::default()
    }];
    app.mode = Some(Mode::Browse);
    app.found.insert(app.on(t), (0..n).collect());
    app.current.insert(app.on(t), 0);
    let ids = Ids {
        big: (t, to),
        small: (st, sto),
        name,
        amount,
        total,
        owner,
        list,
    };
    (app, ids)
}

/// Adds field `f` of occurrence `to` at `x`; returns its object.
fn place(app: &mut App, (to, f): (u32, u32), x: f64) -> &mut LayoutObject {
    let l = &mut app.doc.as_mut().unwrap().layouts[app.layout];
    l.objects.push(LayoutObject {
        id: 100 + l.objects.len() as u64,
        kind: 1,
        field: Some((0x104000 | u64::from(to), f.into(), 1)),
        bounds: Bounds {
            top: 2.0,
            left: x,
            bottom: 22.0,
            right: x + 100.0,
        },
        ..Default::default()
    });
    l.objects.last_mut().unwrap()
}

/// The texts drawn, each with its place.
fn drawn(h: &Harness<'_, App>) -> Vec<(String, egui::Pos2)> {
    let shapes = h.output().shapes.iter();
    let texts = shapes.filter_map(|c| match &c.shape {
        egui::Shape::Text(t) => Some((t.galley.text().to_string(), t.pos)),
        _ => None,
    });
    texts.collect()
}

/// The texts to be seen: not an editor's while it is not entered.
fn seen(h: &Harness<'_, App>) -> Vec<(String, egui::Pos2)> {
    let clear = |t: &egui::Galley| {
        let mut parts = t.job.sections.iter();
        parts.all(|s| s.format.color == Color32::TRANSPARENT)
    };
    let shapes = h.output().shapes.iter();
    let texts = shapes.filter_map(|c| match &c.shape {
        egui::Shape::Text(t) if !clear(&t.galley) => Some((t.galley.text().to_string(), t.pos)),
        _ => None,
    });
    texts.collect()
}

/// The `Name`s drawn.
fn names(h: &Harness<'_, App>) -> Vec<String> {
    let texts = drawn(h).into_iter().map(|t| t.0);
    texts
        .filter(|v| {
            v.strip_prefix('r')
                .is_some_and(|n| n.parse::<u32>().is_ok())
        })
        .collect()
}

/// The window on the layout, switched to `view` once it is entered.
fn shown_as(app: App, view: View) -> Harness<'static, App> {
    let mut h = harness_for(app);
    h.run_steps(1);
    h.state_mut().view = view;
    h
}

/// Values read by a frame where nothing happens.
fn idle(h: &mut Harness<'_, App>) -> u64 {
    h.run_steps(4);
    reads(|| h.run_steps(1)).0
}

/// Preview of a merge field on a summary: in a sub-summary part it shows
/// its group's total, as the printed page does; in the body, the found
/// set's.
#[test]
fn a_merged_summary_in_preview_is_its_groups() {
    let (mut app, i, group, _) = grouped(300, 0);
    sub_summary(&mut app, &i, group);
    let mut h = shown_as(app, View::List);
    let mut seen = BTreeSet::new();
    for page in 0..12 {
        h.state_mut().page = page;
        h.run_steps(2);
        let texts = drawn(&h).into_iter().map(|t| t.0);
        seen.extend(texts.filter(|t| t.starts_with("T ")));
    }
    let want = ["T 120", "T 300", "T 60"].map(String::from);
    assert_eq!(seen, want.into());
}

/// In List view too, a summary in a sub-summary part shows its group's
/// value, as a field and merged in text; a running one, the value at the
/// group's last record. In the body they show the found set's.
#[test]
fn a_summary_in_a_list_views_sub_summary_is_its_groups() {
    let (mut app, i, group, _) = grouped(300, 0);
    let d = app.doc.as_mut().unwrap();
    let mut run = FieldSpec::summary("Run", SummaryOp::Total, i.amount);
    if let fmp12::schema_edit::FieldType::Summary { running, .. } = &mut run.field_type {
        *running = true;
    }
    d.db.add_field(&mut d.file, i.big.0, &run).unwrap();
    // Two groups, r0 and r1 then r120, each sorted by name.
    app.found.insert(app.on(i.big.0), vec![0, 1, 120]);
    let sort = [group, i.name].map(|f| (f, Order::Ascending).into());
    app.last_sort.insert(app.on(i.big.0), sort.to_vec());
    let l = &mut app.doc.as_mut().unwrap().layouts[app.layout];
    let sub = |top, by| Part {
        kind: part::LEADING_SUB_SUMMARY,
        top,
        height: 24.0,
        break_field: Some((i.big.1, by)),
        ..Default::default()
    };
    l.parts[0].top = 48.0;
    l.parts.splice(0..0, [sub(0.0, group), sub(24.0, i.name)]);
    for (top, text) in [(2.0, "G"), (26.0, "N"), (50.0, "B")] {
        let o = place(&mut app, (i.big.1, i.total), 10.0);
        (o.bounds.top, o.bounds.bottom) = (top, top + 20.0);
        let o = place(&mut app, (i.big.1, i.total), 130.0);
        (o.kind, o.field) = (fmp12::layouts::kind::TEXT, None);
        o.text = Some(format!("{text} <<Sum>> <<Run>>"));
        (o.bounds.top, o.bounds.bottom) = (top, top + 20.0);
    }
    let mut h = shown_as(app, View::List);
    for mode in [Mode::Browse, Mode::Preview] {
        h.state_mut().mode = Some(mode);
        h.run_steps(3);
        // Below the toolbars, row by row: the field, then the text.
        let mut seen = drawn(&h);
        seen.retain(|t| t.1.y > 100.0);
        seen.sort_by(|a, b| (a.1.y, a.1.x).partial_cmp(&(b.1.y, b.1.x)).unwrap());
        let seen: Vec<_> = seen.iter().map(|t| t.0.as_str()).collect();
        let want = "2 G 2 2 1 N 1 1 3 B 3 1 1 N 1 2 3 B 3 2 1 G 1 3 1 N 1 3 3 B 3 3";
        assert_eq!(seen.join(" "), want, "{mode:?}");
    }
}

/// PRT-D2 R20: a running summary in a header or a grand summary is its
/// value over the whole found set, that of the record in the body; as a
/// field and merged in text.
#[test]
fn a_running_summary_in_a_header_is_the_whole_found_sets() {
    let (mut app, i, ..) = grouped(300, 0);
    let d = app.doc.as_mut().unwrap();
    let mut run = FieldSpec::summary("Run", SummaryOp::Total, i.amount);
    if let fmp12::schema_edit::FieldType::Summary { running, .. } = &mut run.field_type {
        *running = true;
    }
    let run = d.db.add_field(&mut d.file, i.big.0, &run).unwrap();
    app.found.insert(app.on(i.big.0), vec![0, 1, 120]);
    let l = &mut app.doc.as_mut().unwrap().layouts[app.layout];
    let fixed = |kind, top| Part {
        kind,
        top,
        height: 24.0,
        ..Default::default()
    };
    l.parts[0].top = 48.0;
    let above = [
        fixed(part::HEADER, 0.0),
        fixed(part::LEADING_GRAND_SUMMARY, 24.0),
    ];
    l.parts.splice(0..0, above);
    for (top, text) in [(2.0, "H"), (26.0, "G"), (50.0, "B")] {
        let o = place(&mut app, (i.big.1, run), 10.0);
        (o.bounds.top, o.bounds.bottom) = (top, top + 20.0);
        let o = place(&mut app, (i.big.1, run), 130.0);
        (o.kind, o.field) = (fmp12::layouts::kind::TEXT, None);
        o.text = Some(format!("{text} <<Run>>"));
        (o.bounds.top, o.bounds.bottom) = (top, top + 20.0);
    }
    let mut h = shown_as(app, View::Form);
    h.run_steps(2);
    let mut seen = drawn(&h);
    seen.retain(|t| t.1.y > 100.0);
    seen.sort_by(|a, b| (a.1.y, a.1.x).partial_cmp(&(b.1.y, b.1.x)).unwrap());
    let seen: Vec<_> = seen.iter().map(|t| t.0.as_str()).collect();
    assert_eq!(seen.join(" "), "3 H 3 3 G 3 1 B 1");
}

/// Summaries in Preview, merged in text or in a field object, are not for
/// an account that sees no record through the layout, nor the table.
#[test]
fn a_summary_in_preview_needs_the_right_to_the_records() {
    use fmp12::security::{LAYOUTS, Level, NO_ACCESS, RecordAccess, TableAccess, VIEW_ONLY};
    for (through, view, seen) in [
        (VIEW_ONLY, Level::Yes, true),
        (NO_ACCESS, Level::Yes, false),
        (VIEW_ONLY, Level::No, false),
    ] {
        let (mut app, i, group, _) = grouped(300, 0);
        sub_summary(&mut app, &i, group);
        place(&mut app, (i.big.1, i.total), 130.0);
        let id = app.doc.as_ref().unwrap().layouts[app.layout].id;
        crate::ui_tests::restrict(&mut app, |s| {
            let mut access = RecordAccess::ALL;
            access.view = view;
            let a = TableAccess {
                access,
                ..Default::default()
            };
            s.tables.insert(i.big.0, a);
            s.set_item(LAYOUTS, Some(id), VIEW_ONLY, through);
        });
        let mut h = shown_as(app, View::List);
        h.run_steps(2);
        let texts: BTreeSet<_> = drawn(&h).into_iter().map(|t| t.0).collect();
        let no = tr(engine::NO_ACCESS_TEXT);
        for (value, refused) in [("300", no.to_string()), ("T 300", format!("T {no}"))] {
            let has = (texts.contains(value), texts.contains(&refused));
            assert_eq!(has, (seen, !seen), "{through} {view:?} {value}: {texts:?}");
        }
    }
}

/// List view and Table view draw the rows in sight only; the row being
/// typed in stays in use when scrolled away.
#[test]
fn list_and_table_views_draw_the_rows_in_sight() {
    for view in [View::List, View::Table] {
        let run = |n: usize| {
            let (mut app, i) = big(n, 0);
            place(&mut app, (i.big.1, i.name), 10.0);
            place(&mut app, (i.big.1, i.total), 130.0);
            let mut h = shown_as(app, view);
            let work = idle(&mut h);
            (work, names(&h), h, i)
        };
        let (few, seen, ..) = run(60);
        let (many, seen_many, mut h, i) = run(40_000);
        // In List view the margin's rows are drawn too: the first ones.
        assert!(seen.len() >= 30, "{view:?}: {seen:?}");
        assert_eq!(seen[..30], seen_many[..30], "{view:?}");
        assert!(seen_many.len() < 100, "{view:?}: {} rows", seen_many.len());
        assert!(many < 2 * few + 50, "{view:?}: {few} then {many}");
        // Typing goes on in a row scrolled out of view.
        let at = drawn(&h).into_iter().find(|t| t.0 == "r0").unwrap().1;
        let first = at + egui::vec2(3.0, 5.0);
        crate::journey_tests::press(&mut h, first);
        h.event(egui::Event::Text("x".into()));
        h.run_steps(2);
        h.event(egui::Event::PointerMoved(first));
        for _ in 0..20 {
            h.event(egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0.0, -400.0),
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Wheel,
                modifiers: Default::default(),
            });
            h.run_steps(1);
        }
        let far = names(&h);
        assert!(!far.contains(&"r3".to_string()), "{view:?}: {far:?}");
        h.event(egui::Event::Text("y".into()));
        h.run_steps(2);
        let v = h.state().doc.as_ref().unwrap().db.value(i.big.0, 0, i.name);
        let v = v.to_text();
        assert!(v.contains('x') && v.contains('y') && v.len() == 4, "{v}");
    }
}

/// In List view the header and the footer stay at the window's top and
/// bottom while the records scroll between them: no row is drawn over
/// them, and a click there is not on the row beneath. The title header and
/// footer do not show. In Form view they all scroll with the layout.
#[test]
fn a_lists_header_and_footer_stay() {
    for (view, body) in [(View::List, 24.0), (View::Form, 3000.0)] {
        let (mut app, i) = big(200, 0);
        let part = |kind, top, height| Part {
            kind,
            top,
            height,
            ..Default::default()
        };
        let foot = 50.0 + body;
        app.doc.as_mut().unwrap().layouts[app.layout].parts = vec![
            part(part::TITLE_HEADER, 0.0, 20.0),
            part(part::HEADER, 20.0, 30.0),
            part(part::BODY, 50.0, body),
            part(part::FOOTER, foot, 26.0),
            part(part::TITLE_FOOTER, foot + 26.0, 40.0),
        ];
        for (top, text) in [
            (52.0, None),
            (0.0, Some("First")),
            (24.0, Some("Head")),
            (foot + 3.0, Some("Foot")),
            (foot + 40.0, Some("Last")),
        ] {
            let o = place(&mut app, (i.big.1, i.name), 10.0);
            (o.bounds.top, o.bounds.bottom) = (top, top + 20.0);
            if text.is_some() {
                (o.kind, o.field) = (fmp12::layouts::kind::TEXT, None);
                o.text = text.map(String::from);
            }
        }
        let mut h = shown_as(app, view);
        h.run_steps(3);
        let y = |h: &Harness<'_, App>, s: &str| {
            let at = drawn(h).into_iter().find(|t| t.0 == s);
            at.map(|t| t.1.y)
        };
        let origin = egui::Id::NULL.with("bc_browse_origin");
        let top: egui::Pos2 = h.ctx.data(|d| d.get_temp(origin)).unwrap();
        // The header's.
        let top = top + egui::vec2(0.0, 20.0);
        let (head, foot) = (y(&h, "Head"), y(&h, "Foot"));
        assert_eq!(y(&h, "First").is_some(), view == View::Form);
        // Two rows and some: the third is cut by the header.
        crate::entry_tests::wheel(&mut h, top + egui::vec2(40.0, 200.0), -55.0);
        if view == View::Form {
            assert_eq!(y(&h, "Head"), head.map(|y| y - 55.0));
            continue;
        }
        let ends = (head, foot);
        assert_eq!((y(&h, "Head"), y(&h, "Foot")), ends);
        // At the window's top, not under the title header's place.
        let text = |c: &egui::epaint::ClippedShape| match &c.shape {
            egui::Shape::Text(t) if t.galley.text() == "Head" => Some(t.pos.y - c.clip_rect.top()),
            _ => None,
        };
        let under = h.output().shapes.iter().find_map(text).unwrap();
        assert!((0.0..20.0).contains(&under), "{under}");
        // Nor egui's fade at the edge of a scrolled page.
        let header = egui::Rect::from_min_size(top, egui::vec2(300.0, 30.0));
        let fades = |c: &egui::epaint::ClippedShape| {
            matches!(c.shape, egui::Shape::Mesh(_))
                && c.shape.visual_bounding_rect().intersects(header)
        };
        assert!(!h.output().shapes.iter().any(fades));
        // The footer's top: `Foot` is 3 points under it, `Head` 4 under the
        // header's.
        let foot = foot.unwrap() - head.unwrap() + top.y + 1.0;
        let rows: Vec<_> = (h.output().shapes.iter())
            .filter(
                |c| matches!(&c.shape, egui::Shape::Text(t) if t.galley.text().starts_with('r')),
            )
            .map(|c| c.clip_rect.intersect(c.shape.visual_bounding_rect()))
            .filter(|r| r.is_positive())
            .collect();
        assert!(rows.len() > 10, "{rows:?}");
        let between = |r: &egui::Rect| r.top() > top.y + 29.9 && r.bottom() < foot + 0.1;
        assert!(rows.iter().all(between), "{rows:?}");
        // Under the header is the third record's row.
        let record = |h: &Harness<'_, App>| *h.state().current.values().next().unwrap();
        crate::journey_tests::press(&mut h, top + egui::vec2(300.0, 20.0));
        h.run_steps(2);
        assert_eq!(record(&h), 0);
        crate::journey_tests::press(&mut h, top + egui::vec2(300.0, 60.0));
        h.run_steps(2);
        assert_eq!(record(&h), 3);
        // After the last record comes the footer, and no title footer.
        crate::entry_tests::wheel(&mut h, top + egui::vec2(40.0, 200.0), -99999.0);
        assert_eq!((y(&h, "Head"), y(&h, "Foot")), ends);
        assert_eq!(y(&h, "Last"), None);
        let last = |c: &egui::epaint::ClippedShape| match &c.shape {
            egui::Shape::Text(t) if t.galley.text() == "r199" => Some(t.pos.y),
            _ => None,
        };
        let last = h.output().shapes.iter().find_map(last).unwrap();
        assert!((0.0..24.0).contains(&(foot - last)), "{last}");
    }
}

/// New Record in Table view: the new row comes into sight, and typing goes
/// into its first column that takes text, whatever the tab order, past
/// checkboxes and radio buttons.
#[test]
fn a_new_record_in_a_table_is_typed_in() {
    for (display, x) in [(0, 220.0), (3, 55.0), (4, 55.0)] {
        let (mut app, i) = big(200, 0);
        place(&mut app, (i.big.1, i.total), 0.0);
        place(&mut app, (i.big.1, i.name), 110.0);
        let o = place(&mut app, (i.big.1, i.amount), x);
        (o.display, o.value_list) = (display, Some(i.list));
        let l = app.layout;
        let l = &mut app.doc.as_mut().unwrap().layouts[l];
        l.tab_order = l.objects.iter().rev().map(|o| o.id).collect();
        let mut h = shown_as(app, View::Table);
        h.run_steps(4);
        for (n, new) in ["Ada", "Eli"].into_iter().enumerate() {
            h.state_mut().new_record();
            h.run_steps(4);
            h.event(egui::Event::Text(new.into()));
            h.run_steps(2);
            let db = &h.state().doc.as_ref().unwrap().db;
            assert_eq!(db.field_text(i.big.0, 200 + n, i.name, 1), new);
            assert!(drawn(&h).iter().any(|t| t.0 == new));
        }
    }
}

/// With a picture in the first column, New Record enters its cell, and Tab
/// goes on to the next.
#[test]
fn a_new_record_in_a_table_enters_a_picture() {
    let (mut app, i) = big(3, 0);
    let d = app.doc.as_mut().unwrap();
    let photo = FieldSpec::new("Photo", DataType::Container);
    let photo = d.db.add_field(&mut d.file, i.big.0, &photo).unwrap();
    place(&mut app, (i.big.1, i.name), 110.0);
    place(&mut app, (i.big.1, photo), 0.0);
    let mut h = shown_as(app, View::Table);
    h.run_steps(4);
    h.state_mut().new_record();
    h.run_steps(4);
    let cell = Some((i.big.0, 3, photo, 1));
    assert_eq!(crate::container::active(&h.ctx), cell);
    h.key_press(egui::Key::Tab);
    h.run_steps(3);
    assert_eq!(crate::container::active(&h.ctx), None);
    h.event(egui::Event::Text("Ada".into()));
    h.run_steps(2);
    let db = &h.state().doc.as_ref().unwrap().db;
    assert_eq!(db.field_text(i.big.0, 3, i.name, 1), "Ada");
}

/// FND-06 §2.3: a summary field shows its value over the found set and
/// takes no typing, in a form and in a table; it is not summed again on
/// each frame.
#[test]
fn a_summary_field_shows_the_found_sets_total() {
    for view in [View::Form, View::Table] {
        let (mut app, i) = big(5000, 0);
        place(&mut app, (i.big.1, i.total), 10.0);
        app.found.insert(app.on(i.big.0), (0..1234).collect());
        let mut h = shown_as(app, view);
        assert!(idle(&mut h) < 500, "{view:?}");
        assert!(drawn(&h).iter().any(|t| t.0 == "1234"), "{view:?}");
        // No editor below the toolbars.
        let editors = |h: &Harness<'_, App>| {
            let all = h.query_all_by_role(Role::TextInput);
            all.filter(|n| n.rect().top() > 125.0).count()
        };
        assert_eq!(editors(&h), 0, "{view:?}");
        let d = h.state().doc.as_ref().unwrap();
        let found: Vec<usize> = (0..1234).collect();
        let sums = &d.shown(i.big.0, &found, &[]).sums;
        let (work, v) = reads(|| sums.at(&d.db, (i.big.0, i.total), 0, &found, &[]));
        // Already worked out by drawing it.
        assert_eq!((work, v.to_text().as_str()), (0, "1234"), "{view:?}");
        // The data changes: so does the total.
        let d = h.state_mut().doc.as_mut().unwrap();
        d.db.set_values(i.big.0, 0, &[(i.amount, "11".into())]);
        h.run_steps(2);
        assert!(drawn(&h).iter().any(|t| t.0 == "1244"), "{view:?}");
        let d = h.state().doc.as_ref().unwrap();
        let sums = &d.shown(i.big.0, &found, &[]).sums;
        let (work, v) = reads(|| sums.at(&d.db, (i.big.0, i.total), 0, &found, &[]));
        assert_eq!((work, v.to_text().as_str()), (0, "1244"), "{view:?}");
    }
}

/// A drop-down list, a filtered portal and a related field: nothing is
/// read or hashed again while nothing changes, and a change shows.
#[test]
fn idle_frames_read_nothing_again() {
    let (mut app, i) = big(3000, 2000);
    let o = place(&mut app, (i.big.1, i.name), 10.0);
    (o.display, o.value_list) = (1, Some(i.list));
    place(&mut app, (i.small.1, i.owner), 130.0);
    let names = fmp12::calc::FileNames::load(&app.doc.as_ref().unwrap().file).unwrap();
    let filter = fmp12::calc::compile("Exact ( Small::Owner ; \"R0\" )", i.small.1, &names);
    let o = place(&mut app, (i.small.1, i.owner), 250.0);
    (o.kind, o.field) = (9, None);
    o.portal = Some((0x104000 | u64::from(i.small.1), 5, 1));
    o.portal_flags = fmp12::layouts::portal_flags::FILTER;
    o.portal_filter = Some(filter.unwrap().tokens);
    let portal = o.clone();
    let mut h = harness_for(app);
    assert!(idle(&mut h) < 100);
    let hashed = HASHED.with(|n| n.get());
    h.run_steps(5);
    assert_eq!(HASHED.with(|n| n.get()), hashed);
    let rows = |h: &Harness<'_, App>| {
        let d = h.state().doc.as_ref().unwrap();
        portal_rows(d, &portal, i.big.1, 0, i.small.1, &[]).len()
    };
    assert_eq!(rows(&h), 1000);

    // One write of each kind: seen at once.
    let d = h.state_mut().doc.as_mut().unwrap();
    d.db.set_values(i.small.0, 0, &[(i.owner, "R0".into())]);
    d.db.set_values(i.big.0, 7, &[(i.name, "new one".into())]);
    assert!(
        d.list_items(i.list, None)
            .0
            .contains(&"new one".to_string())
    );
    assert_eq!(rows(&h), 1001);
    let d = h.state_mut().doc.as_mut().unwrap();
    d.db.delete_record(i.small.0, 0);
    assert_eq!(rows(&h), 1000);
    let d = h.state_mut().doc.as_mut().unwrap();
    let before = d.related_cache.fingerprint(&d.db);
    let db = &mut d.db;
    let r = db.new_record(i.small.0).unwrap();
    db.set_values(i.small.0, r, &[(i.owner, "R0".into())]);
    assert_ne!(d.related_cache.fingerprint(&d.db), before);
    assert_eq!(rows(&h), 1001);
}

/// A portal kept for drawing is filtered again when a script asks for its
/// rows with a `$$` variable it just set, before any new frame.
#[test]
fn a_kept_portal_follows_the_variables() {
    let (mut app, i) = big(10, 30); // Half of them "r0", half "R0".
    let names = fmp12::calc::FileNames::load(&app.doc.as_ref().unwrap().file).unwrap();
    let filter = fmp12::calc::compile("Exact ( Small::Owner ; $$who )", i.small.1, &names);
    let o = place(&mut app, (i.small.1, i.owner), 250.0);
    (o.kind, o.field) = (9, None);
    o.portal = Some((0x104000 | u64::from(i.small.1), 5, 1));
    o.portal_flags = fmp12::layouts::portal_flags::FILTER;
    o.portal_filter = Some(filter.unwrap().tokens);
    let portal = o.clone();
    let d = app.doc.as_mut().unwrap();
    let owner = d.db.value(i.small.0, 0, i.owner);
    let rows = |d: &Doc| portal_rows(d, &portal, i.big.1, 0, i.small.1, &[]).len();
    for (who, n) in [(owner, 15), (calc::Value::text("no one"), 0)] {
        d.db.windows.globals.insert(("$$who".into(), 1), who);
        assert_eq!((rows(d), rows(d)), (n, n));
    }
}

/// Table view on paper, in Preview and in the PDF: the columns' titles on
/// every page and a row per record, the columns in their places on screen
/// (one hidden, one widened, a portal's field of another table last).
#[test]
fn table_view_prints_its_table() {
    let (mut app, i) = big(50, 1);
    for (f, x) in [(i.name, 0.0), (i.amount, 110.0), (i.total, 220.0)] {
        place(&mut app, (i.big.1, f), x);
    }
    place(&mut app, (i.small.1, i.owner), 330.0);
    let mut h = shown_as(app, View::Table);
    h.set_size(egui::vec2(1000.0, 1000.0));
    h.run_steps(2);
    h.get_by_label("Sum").click_secondary();
    h.run_steps(2);
    h.get_by_label(views::tv("Hide Field")).click();
    h.run_steps(2);
    let edge = h.get_by_label("Name").rect().right_center();
    for (dx, pressed) in [(0.0, Some(true)), (40.0, None), (40.0, Some(false))] {
        let pos = edge + egui::vec2(dx, 0.0);
        h.event(egui::Event::PointerMoved(pos));
        if let Some(pressed) = pressed {
            h.event(egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            });
        }
        h.run_steps(1);
    }
    // The first row's values, from the first one's left.
    let row = |h: &Harness<'_, App>| -> Vec<(String, f32)> {
        let texts = seen(h);
        let first = texts.iter().find(|t| t.0 == "r0").unwrap().1;
        let same = |t: &&(String, egui::Pos2)| (t.1.y - first.y).abs() < 3.0;
        let from = |t: &(String, egui::Pos2)| (t.0.clone(), t.1.x - first.x);
        texts.iter().filter(same).map(from).collect()
    };
    let screen = row(&h);
    assert_eq!(screen.len(), 3, "{screen:?}");
    assert!((screen[1].1 - 160.0).abs() < 3.0, "{screen:?}");

    h.state_mut().mode = Some(Mode::Preview);
    h.run_steps(3);
    assert_eq!(h.state().pages, 2);
    let paper = row(&h);
    let near = |(a, b): (&(String, f32), &(String, f32))| a.0 == b.0 && (a.1 - b.1).abs() < 4.0;
    assert_eq!(paper.len(), 3, "{paper:?}");
    assert!(
        paper.iter().zip(&screen).all(near),
        "{paper:?} for {screen:?}"
    );
    let mut rows = Vec::new();
    for page in 0..2 {
        h.state_mut().page = page;
        h.run_steps(3);
        let titles = drawn(&h).into_iter().map(|t| t.0);
        let titles = titles.filter(|t| ["Name", "Amount", "Sum", "::Owner"].contains(&&**t));
        let titles: Vec<String> = titles.collect();
        assert_eq!(titles, ["Name", "Amount", "::Owner"], "page {page}");
        rows.extend(names(&h));
    }
    rows.dedup(); // r0 is its Owner too.
    assert_eq!(rows, (0..50).map(|n| format!("r{n}")).collect::<Vec<_>>());

    let pdf = h.state_mut().pdf_bytes_as(None, &Default::default());
    let text = fmstore::pdf::text::text(&pdf.unwrap());
    let titles = "Name Amount ::Owner";
    let (titles, rows): (Vec<&str>, Vec<&str>) = text.split('\r').partition(|l| *l == titles);
    assert_eq!(titles.len(), 2, "{text:?}");
    let want = (0..50).map(|n| format!("r{n} 1{}", if n == 0 { " r0" } else { "" }));
    assert_eq!(rows, want.collect::<Vec<_>>());
}

/// A printed cell breaks its text into lines. A number too long for it shows
/// as "?" instead: cut or broken, it would look like a shorter one.
#[test]
fn a_printed_cell_breaks_its_text_only() {
    let (mut app, i) = big(1, 0);
    place(&mut app, (i.big.1, i.name), 0.0);
    // (As typed: shortened, as in General format, it may fit.)
    let mut typed = fmp12::formats::Format::new_default();
    typed.fmt.number.style = fmp12::formats::NumberStyle::AsEntered;
    place(&mut app, (i.big.1, i.amount), 110.0).format = Some(typed);
    let long = "12345678901234567890";
    let values = [(i.name, "two\rlines".into()), (i.amount, long.into())];
    let db = &mut app.doc.as_mut().unwrap().db;
    db.set_values(i.big.0, 0, &values);
    app.mode = Some(Mode::Preview);
    let mut h = shown_as(app, View::Table);
    h.run_steps(3);
    let texts: Vec<String> = drawn(&h).into_iter().map(|t| t.0).collect();
    let cells = ["two", "lines", "?"].map(|c| texts.iter().any(|t| t == c));
    assert_eq!(cells, [true; 3], "{texts:?}");
    let pdf = h.state_mut().pdf_bytes_as(None, &Default::default());
    let text = fmstore::pdf::text::text(&pdf.unwrap());
    assert_eq!(text, "Name Amount\rtwo\rlines\r?");
}

/// A printed cell shows a number the way its field on the layout does.
#[test]
fn a_printed_cell_has_its_fields_format() {
    let (mut app, i) = big(1, 0);
    place(&mut app, (i.big.1, i.name), 0.0);
    let mut two = fmp12::formats::Format::new_default();
    let number = &mut two.fmt.number;
    number.style = fmp12::formats::NumberStyle::Decimal;
    number.decimals = Some(2);
    place(&mut app, (i.big.1, i.amount), 110.0).format = Some(two);
    let values = [(i.name, "Ada".into()), (i.amount, "123".into())];
    let db = &mut app.doc.as_mut().unwrap().db;
    db.set_values(i.big.0, 0, &values);
    let mut h = shown_as(app, View::Table);
    h.run_steps(3);
    let pdf = h.state_mut().pdf_bytes_as(None, &Default::default());
    let text = fmstore::pdf::text::text(&pdf.unwrap());
    assert_eq!(text, "Name Amount\rAda 123.00");
}

/// On the screen too. A cell clicked into shows the value as typed. A number
/// wider than its cell shows as "?" (FileMaker Pro 26.0.1).
#[test]
fn a_cell_has_its_fields_format() {
    let (mut app, i) = big(2, 0);
    place(&mut app, (i.big.1, i.name), 0.0);
    let mut two = fmp12::formats::Format::new_default();
    let number = &mut two.fmt.number;
    number.style = fmp12::formats::NumberStyle::Decimal;
    number.decimals = Some(2);
    place(&mut app, (i.big.1, i.amount), 110.0).format = Some(two);
    let db = &mut app.doc.as_mut().unwrap().db;
    db.set_values(i.big.0, 0, &[(i.amount, "123".into())]);
    db.set_values(i.big.0, 1, &[(i.amount, "1".repeat(40))]);
    let mut h = shown_as(app, View::Table);
    h.run_steps(3);
    let all = seen(&h);
    let at = |text: &str| all.iter().find(|x| x.0 == text).map(|x| x.1);
    let cell = at("123.00").expect("the field's format");
    assert!(at("123").is_none());
    // A value shown as typed starts at the same place, here in the column of
    // 120 points before this one.
    let [wide, typed] = ["?", "r0"].map(|text| at(text).unwrap().x);
    assert_eq!([wide, typed + 120.0], [cell.x; 2]);
    h.hover_at(cell + egui::vec2(4.0, 4.0));
    h.run_steps(2);
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: cell + egui::vec2(4.0, 4.0),
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        });
        h.run_steps(1);
    }
    h.run_steps(3);
    let all: Vec<_> = seen(&h).into_iter().map(|x| x.0).collect();
    assert!(all.iter().any(|x| x == "123"), "{all:?}");
    assert!(!all.iter().any(|x| x == "123.00"));
}

/// A form shows a number wider than its field as "?" too, and the whole
/// number while it is entered (FileMaker Pro 26.0.1). A text is broken.
#[test]
fn a_number_too_wide_for_its_field() {
    let (mut app, i) = big(1, 0);
    let long = "1".repeat(40);
    place(&mut app, (i.big.1, i.name), 0.0);
    // (As typed: shortened, as in General format, it may fit.)
    let mut typed = fmp12::formats::Format::new_default();
    typed.fmt.number.style = fmp12::formats::NumberStyle::AsEntered;
    place(&mut app, (i.big.1, i.amount), 110.0).format = Some(typed);
    let db = &mut app.doc.as_mut().unwrap().db;
    let both = [i.name, i.amount].map(|f| (f, long.clone()));
    db.set_values(i.big.0, 0, &both);
    let mut h = shown_as(app, View::Form);
    h.run_steps(3);
    let marks = |h: &Harness<'_, App>| -> Vec<egui::Pos2> {
        let all = seen(h).into_iter();
        all.filter(|t| t.0 == "?").map(|t| t.1).collect()
    };
    let [at] = marks(&h)[..] else {
        panic!("{:?}", seen(&h))
    };
    let click = |h: &mut Harness<'_, App>, pos| {
        h.event(egui::Event::PointerMoved(pos));
        for pressed in [true, false] {
            h.event(egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            });
            h.run_steps(2);
        }
    };
    click(&mut h, at);
    assert!(marks(&h).is_empty());
    assert!(seen(&h).iter().any(|t| t.0 == long), "{:?}", seen(&h));
    // Into the other field.
    click(&mut h, at - egui::vec2(110.0, 0.0));
    assert_eq!(marks(&h).len(), 1);
}

/// A printed table's cells look like their fields, its titles like the first
/// one. On a Mac the layout's Table View Properties may take their colours,
/// make large type smaller and move the texts away from the lines.
#[test]
fn a_printed_table_looks_like_its_fields() {
    use crate::look;
    use fmp12::layouts::setup::{COMFORTABLE, SYSTEM_APPEARANCE, USUAL};
    use fmp12::theme::with_local_prop;
    use fmp12::theme::{Length, NORMAL, ObjectStyle, Rgba, SELF, Unit, Value, prop};
    let (mut app, i) = big(1, 0);
    let (unit, a) = (Unit::Pt, 1.0);
    let size = |value| (prop::FONT_SIZE, Value::Length(Length { value, unit }));
    let red = Value::Color(Rgba {
        r: 1.0,
        g: 0.0,
        b: 0.0,
        a,
    });
    let yellow = Value::Color(Rgba {
        r: 1.0,
        g: 1.0,
        b: 0.0,
        a,
    });
    let style = |rules: &[(u32, Value)]| {
        let set =
            |raw: Vec<u8>, (p, v): &(u32, Value)| with_local_prop(&raw, SELF, NORMAL, *p, Some(v));
        rules.iter().fold(Vec::new(), set)
    };
    let small = [
        size(10.0),
        (prop::FONT_WEIGHT, Value::Enum(2)),
        (prop::TEXT_ALIGN, Value::Enum(3)),
    ];
    let large = [
        size(20.0),
        (prop::FONT_STYLE, Value::Enum(2)),
        (prop::COLOR, red),
        (prop::BACKGROUND_COLOR, yellow),
        (prop::VERTICAL_ALIGN, Value::Enum(2)),
    ];
    place(&mut app, (i.big.1, i.name), 0.0).style_raw = style(&small);
    place(&mut app, (i.big.1, i.amount), 110.0).style_raw = style(&large);
    // The titles and the cells: type, alignments, room at the left, colours.
    let mut looks = |options| {
        let d = app.doc.as_mut().unwrap();
        d.layouts[app.layout].options = options;
        let l = d.layouts[app.layout].clone();
        let paper = app.table_on_paper(i.big.0, &l);
        // Rows for the largest type, a heading for the first column's.
        let [head, row] = [0, 1].map(|p| paper.parts[p].height);
        assert!(head < 20.0 && row > 21.0, "{head} {row}");
        let theme = fmp12::theme::of_layout(&app.doc.as_ref().unwrap().db.themes, &l);
        let look = |o: &LayoutObject| {
            let l = look::resolve(theme.as_deref(), &ObjectStyle::parse(&o.style_raw));
            let (type_, place) = (
                (l.font_size, l.bold, l.italic),
                (l.align, l.valign, l.padding[3]),
            );
            (type_, place, l.color.r() > 200, l.background.is_some())
        };
        let (titles, cells): (Vec<_>, Vec<_>) =
            (paper.objects.iter()).partition(|o| o.text.is_some());
        [titles, cells].map(|v| v.into_iter().map(look).collect::<Vec<_>>())
    };
    let own = looks(USUAL & !SYSTEM_APPEARANCE);
    let title = ((10.0, true, false), (1, 0, 0.0), false, false);
    let cells = [
        ((20.0, false, true), (0, 2, 0.0), true, true),
        ((10.0, true, false), (2, 1, 0.0), false, false),
    ];
    assert_eq!(own, [vec![title; 2], cells.to_vec()]);
    let [usual, plain] = [USUAL, USUAL & !COMFORTABLE].map(looks);
    if !cfg!(target_os = "macos") {
        assert_eq!([&usual, &plain], [&own; 2]);
        return;
    }
    let cells = [
        ((16.0, false, true), (0, 0, 6.0), false, false),
        ((10.0, true, false), (2, 0, 6.0), false, false),
    ];
    assert_eq!(usual[1], cells);
    let cells = [
        ((20.0, false, true), (0, 2, 0.0), false, false),
        ((10.0, true, false), (2, 1, 0.0), false, false),
    ];
    assert_eq!(plain[1], cells);
    // In a low row the texts stand higher, so that no letter is cut.
    let above = |app: &mut App, heights| {
        let l = &mut app.doc.as_mut().unwrap().layouts[app.layout];
        (l.options, l.table.heights) = (USUAL, heights);
        let l = l.clone();
        let paper = app.table_on_paper(i.big.0, &l);
        let cell = paper.objects.iter().find(|o| o.text.is_none()).unwrap();
        let theme = fmp12::theme::of_layout(&app.doc.as_ref().unwrap().db.themes, &l);
        look::resolve(theme.as_deref(), &ObjectStyle::parse(&cell.style_raw)).padding[0]
    };
    assert_eq!(above(&mut app, None), 3.0);
    assert!(above(&mut app, Some((20.0, 17.0))) < 2.0);
}

/// In a table that the file keeps, a printed cell's text stands where its
/// column says, wherever the field on the form has it. A field that is only in
/// the table has its column's look.
#[test]
fn a_printed_cell_stands_where_its_column_says() {
    use crate::look;
    use fmp12::layouts::Layout;
    use fmp12::layouts::setup::{SYSTEM_APPEARANCE, USUAL};
    use fmp12::theme::with_local_prop;
    use fmp12::theme::{Length, NORMAL, ObjectStyle, SELF, Unit, Value, prop};
    let style = |down, value| {
        let size = Value::Length(Length {
            value,
            unit: Unit::Pt,
        });
        let down = Value::Enum(down);
        let raw = with_local_prop(&[], SELF, NORMAL, prop::FONT_SIZE, Some(&size));
        with_local_prop(&raw, SELF, NORMAL, prop::VERTICAL_ALIGN, Some(&down))
    };
    // The file makes each column like its field: in the middle, at the bottom.
    let (bytes, i, l) = on_a_form(|i| vec![i.name, i.amount]);
    let mut app = App::default();
    app.open("Big".into(), bytes);
    let d = app.doc.as_mut().unwrap();
    let form = d.db.layouts.iter_mut().find(|x| x.id == l).unwrap();
    let styles = [style(1, 12.0), style(2, 20.0)];
    for (o, style) in form.objects.iter_mut().zip(styles) {
        o.style_raw = style;
    }
    crate::design::write_layouts(d).unwrap();
    let column = |field| fmstore::layouts::TableColumn {
        field: fmstore::scripts::FieldRef {
            occurrence: 0x104000 | i.big.1,
            field,
        },
        width: 100.0,
        hidden: false,
    };
    let columns = [i.name, i.amount].map(column);
    let bytes = with_columns(&d.db.save(&d.file).unwrap(), l, &columns);
    let mut app = App::default();
    app.open("Big".into(), bytes);
    let d = app.doc.as_ref().unwrap();
    let mut form = d.layouts.iter().find(|x| x.id == l).unwrap().clone();
    let cells = |form: &Layout| {
        let paper = app.table_on_paper(i.big.0, form);
        let theme = fmp12::theme::of_layout(&d.db.themes, form);
        let look = |o: &LayoutObject| {
            let l = look::resolve(theme.as_deref(), &ObjectStyle::parse(&o.style_raw));
            (l.valign, l.font_size, l.padding[0], l.padding[2])
        };
        let cells = paper.objects.iter().filter(|o| o.text.is_none());
        cells.rev().map(look).collect::<Vec<_>>()
    };
    // Then the fields get their texts at the top.
    for o in &mut form.objects {
        o.style_raw = style(0, 12.0);
    }
    form.options = USUAL & !SYSTEM_APPEARANCE;
    form.table.heights = Some((20.0, 60.0));
    assert_eq!(cells(&form), [(1, 12.0, 0.0, 0.0), (2, 12.0, 0.0, 0.0)]);
    form.options = USUAL;
    let room = if cfg!(target_os = "macos") { 3.0 } else { 0.0 };
    assert_eq!(cells(&form), [(1, 12.0, room, room), (2, 12.0, room, room)]);
    form.options = USUAL & !SYSTEM_APPEARANCE;
    form.objects.truncate(1);
    form.table.columns[1].added = true;
    assert_eq!(cells(&form), [(1, 12.0, 0.0, 0.0), (2, 20.0, 0.0, 0.0)]);
}

/// On the screen a cell looks as it does on paper: its field's type, its
/// colours and its side, a long text on several lines. On a Mac the layout's
/// Table View Properties may take the colours and make large type smaller.
#[test]
fn a_cell_looks_like_its_field() {
    use fmp12::layouts::setup::{SYSTEM_APPEARANCE, USUAL};
    use fmp12::theme::{Length, NORMAL, Rgba, SELF, Unit, Value, prop, with_local_prop};
    let (mut app, i) = big(1, 0);
    let (value, unit, a) = (20.0, Unit::Pt, 1.0);
    let ink = |g| {
        Value::Color(Rgba {
            r: 1.0,
            g,
            b: 0.0,
            a,
        })
    };
    let rules = [
        (prop::FONT_SIZE, Value::Length(Length { value, unit })),
        (prop::TEXT_ALIGN, Value::Enum(3)),
        (prop::COLOR, ink(0.0)),
        (prop::BACKGROUND_COLOR, ink(1.0)),
    ];
    let set =
        |raw: Vec<u8>, (p, v): &(u32, Value)| with_local_prop(&raw, SELF, NORMAL, *p, Some(v));
    place(&mut app, (i.big.1, i.name), 0.0).style_raw = rules.iter().fold(Vec::new(), set);
    let db = &mut app.doc.as_mut().unwrap().db;
    db.set_values(i.big.0, 0, &[(i.name, ["Ada"; 9].join(" "))]);
    // The size, the colour and the end of the cell's first line, whether its
    // own fill is painted, and how far down the line stands.
    let mut looks = |options, columns| {
        let l = &mut app.doc.as_mut().unwrap().layouts[app.layout];
        (l.options, l.table.heights) = (options, Some((20.0, 160.0)));
        l.table.columns = columns;
        let mut h = shown_as(std::mem::take(&mut app), View::Table);
        h.run_steps(3);
        let mut lines = Vec::new();
        let mut filled = false;
        for c in &h.output().shapes {
            match &c.shape {
                egui::Shape::Text(t) if t.galley.text().contains("Ada") => {
                    let like = &t.galley.job.sections[0].format;
                    let rows = t.galley.rows.iter().map(|r| r.rect());
                    let ends = rows.map(|r| t.pos + r.right_top().to_vec2());
                    if like.color != Color32::TRANSPARENT {
                        lines.extend(ends.map(|at| (like.font_id.size, like.color, at)));
                    }
                }
                egui::Shape::Rect(r) => filled |= r.fill == Color32::YELLOW,
                _ => {}
            }
        }
        app = std::mem::take(h.state_mut());
        let (size, color, end) = lines[0];
        assert!(lines.len() > 1 && lines[1].2.y > end.y, "{lines:?}");
        ((size, color, filled, end.x.round()), end.y)
    };
    let (own, top) = looks(USUAL & !SYSTEM_APPEARANCE, Vec::new());
    assert_eq!((own.0, own.1, own.2), (20.0, Color32::RED, true));
    let (usual, _) = looks(USUAL, Vec::new());
    let expected = match cfg!(target_os = "macos") {
        true => (16.0, Color32::BLACK, false, own.3 - 6.0),
        false => own,
    };
    assert_eq!(usual, expected);
    // A column kept in the file says where the text stands.
    let low = with_local_prop(
        &[],
        SELF,
        NORMAL,
        prop::VERTICAL_ALIGN,
        Some(&Value::Enum(2)),
    );
    let column = fmp12::layouts::Column {
        field: (i.big.1, i.name),
        width: 120.0,
        hidden: false,
        added: false,
        style_raw: low,
    };
    let (kept, lower) = looks(USUAL & !SYSTEM_APPEARANCE, vec![column]);
    assert_eq!(kept, own);
    assert!(lower > top + 10.0, "{top} {lower}");
}

/// A title too long for its column ends in an ellipsis on paper.
#[test]
fn a_long_title_is_shortened_on_paper() {
    let (mut app, i) = big(1, 0);
    let d = app.doc.as_mut().unwrap();
    let long = "A rather long name for a column";
    (d.db.rename_field(&mut d.file, i.big.0, i.name, long)).unwrap();
    place(&mut app, (i.big.1, i.name), 0.0);
    let l = app.doc.as_ref().unwrap().layouts[app.layout].clone();
    let paper = app.table_on_paper(i.big.0, &l);
    let title = paper
        .objects
        .iter()
        .find_map(|o| o.text.as_deref())
        .unwrap();
    let start = title.strip_suffix('…').unwrap();
    assert!(start.len() > 5 && long.starts_with(start), "{title}");
}

/// A concealed field's column prints as bullets, a portal's field's too;
/// one of the same id in another table does not.
#[test]
fn a_printed_table_conceals() {
    use fmp12::layouts::field_flags::CONCEALED;
    let (mut app, i) = big(1, 1);
    assert_eq!(i.name, i.owner);
    place(&mut app, (i.big.1, i.name), 0.0);
    place(&mut app, (i.big.1, i.amount), 110.0).field_flags = CONCEALED;
    place(&mut app, (i.small.1, i.owner), 220.0).field_flags = CONCEALED;
    app.mode = Some(Mode::Preview);
    let mut h = shown_as(app, View::Table);
    h.run_steps(3);
    let texts: Vec<String> = drawn(&h).into_iter().map(|t| t.0).collect();
    let at = texts.iter().position(|t| t == "::Owner").unwrap();
    let dots = "\u{2022}".repeat(8);
    assert_eq!(texts[at + 1..], ["r0", &dots, &dots]);
    let pdf = h.state_mut().pdf_bytes_as(None, &Default::default());
    let text = fmstore::pdf::text::text(&pdf.unwrap());
    assert_eq!(text, format!("Name Amount ::Owner\rr0 {dots} {dots}"));
}

/// A concealed field's column shows bullets on the screen: a cell typed in,
/// a summary and a portal's fields, but not `<No Access>`; a field of the
/// same id in another table shows its text. Screen readers are told no more.
#[test]
fn a_tables_cells_conceal() {
    use fmp12::layouts::field_flags::CONCEALED;
    use fmp12::security::{NO_ACCESS, RecordAccess, TableAccess};
    let (mut app, i) = big(1, 1);
    assert_eq!(i.name, i.owner);
    let d = app.doc.as_mut().unwrap();
    let pay = FieldSpec::new("Pay", DataType::Text);
    let pay = (d.db.add_field(&mut d.file, i.small.0, &pay)).unwrap();
    d.db.set_values(i.big.0, 0, &[(i.amount, "4217".into())]);
    d.db.set_values(i.small.0, 0, &[(pay, "42 a day".into())]);
    place(&mut app, (i.big.1, i.name), 0.0);
    let hidden = [
        (i.big.1, i.amount),
        (i.big.1, i.total),
        (i.small.1, i.owner),
        (i.small.1, pay),
    ];
    for (n, f) in hidden.into_iter().enumerate() {
        place(&mut app, f, 110.0 * (n + 1) as f64).field_flags = CONCEALED;
    }
    let mut h = shown_as(app, View::Table);
    h.run_steps(3);
    let row = |h: &Harness<'_, App>| -> Vec<String> {
        let texts = seen(h).into_iter().map(|t| t.0);
        let row = texts.skip_while(|t| t != "::Pay");
        row.filter(|t| t != "::Pay" && t != "+").collect()
    };
    let told = |h: &Harness<'_, App>| {
        let all = h.root().children_recursive();
        let mut all = all.filter_map(|n| n.accesskit_node().value());
        all.any(|v| v.contains("42"))
    };
    let dots = |n| "\u{2022}".repeat(n);
    assert_eq!(row(&h), ["r0", &dots(8), &dots(8), &dots(8), &dots(8)]);
    assert!(!told(&h));

    h.get_by_role(Role::PasswordInput).focus();
    h.run_steps(3);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.event(egui::Event::Text("42".into()));
    h.run_steps(3);
    assert_eq!(row(&h)[1], dots(2));
    assert!(!told(&h));
    let db = &h.state().doc.as_ref().unwrap().db;
    assert_eq!(db.field_text(i.big.0, 0, i.amount, 1), "42");

    crate::ui_tests::restrict(h.state_mut(), |s| {
        let mut a = TableAccess {
            access: RecordAccess::ALL,
            ..Default::default()
        };
        a.fields.insert(pay, NO_ACCESS);
        s.tables.insert(i.small.0, a);
    });
    h.run_steps(3);
    assert_eq!(row(&h)[3..], [dots(8), tr(engine::NO_ACCESS_TEXT).into()]);
}

/// A field on the layout twice, once concealed: its column shows what the
/// object in front shows (FileMaker Pro 26), bullets or the text, on the
/// screen and on paper. Screen readers are told no more than that.
#[test]
fn a_table_follows_the_object_in_front() {
    use fmp12::layouts::field_flags::CONCEALED;
    let dots = "\u{2022}".repeat(8);
    // An edit box, a drop-down list, a pop-up menu, checkboxes, radio buttons
    // and a calendar.
    let styles = [0, 1, 2, 3, 4, 6].into_iter();
    for (display, hidden) in styles.flat_map(|d| [(d, true), (d, false)]) {
        let (mut app, i) = big(1, 0);
        // From the front to the back.
        for concealed in [hidden, !hidden] {
            let o = place(&mut app, (i.big.1, i.name), 0.0);
            match concealed {
                true => o.field_flags = CONCEALED,
                false => (o.display, o.value_list) = (display, Some(i.list)),
            }
        }
        let mut h = shown_as(app, View::Table);
        for mode in [Mode::Browse, Mode::Preview] {
            h.state_mut().mode = Some(mode);
            h.run_steps(3);
            let shown: Vec<String> = seen(&h).into_iter().map(|t| t.0).collect();
            let case = format!("{display} {hidden} {mode:?}: {shown:?}");
            assert_eq!(shown.contains(&dots), hidden, "{case}");
            assert_eq!(shown.contains(&"r0".into()), !hidden, "{case}");
            let mut told = h.root().children_recursive();
            let told = told.any(|n| n.accesskit_node().value().as_deref() == Some("r0"));
            assert!(!(told && hidden), "{case}");
        }
    }
}

/// A concealed field shows eight bullets however long its text is, and none
/// when it is empty; while it is typed in, one for each character.
#[test]
fn a_concealed_field_does_not_tell_its_length() {
    use fmp12::layouts::field_flags::CONCEALED;
    // How many bullets each field shows, from the left, and the first's place.
    let dots = |h: &Harness<'_, App>| {
        let mut dots = seen(h);
        dots.retain(|t| !t.0.is_empty() && t.0.chars().all(|c| c == '\u{2022}'));
        dots.sort_by(|a, b| a.1.x.total_cmp(&b.1.x));
        let counts: Vec<_> = dots.iter().map(|t| t.0.chars().count()).collect();
        (counts, dots[0].1)
    };
    for view in [View::Form, View::List, View::Table] {
        let (mut app, i) = big(1, 0);
        let d = app.doc.as_mut().unwrap();
        let [long, empty] = ["Long", "Empty"].map(|n| {
            let f = FieldSpec::new(n, DataType::Text);
            (d.db.add_field(&mut d.file, i.big.0, &f)).unwrap()
        });
        d.db.set_values(i.big.0, 0, &[(long, "twelve signs".into())]);
        let fields = [i.amount, long, empty, i.total];
        for (n, f) in fields.into_iter().enumerate() {
            place(&mut app, (i.big.1, f), 110.0 * n as f64).field_flags = CONCEALED;
        }
        let mut h = shown_as(app, view);
        h.run_steps(3);
        let (shown, at) = dots(&h);
        assert_eq!(shown, [8, 8, 8], "{view:?}");
        // A click on the last bullet, past the end of the text.
        crate::design_kittests::click_at(&mut h, at + egui::vec2(40.0, 6.0));
        h.event(egui::Event::Text("7".into()));
        h.run_steps(3);
        assert_eq!(dots(&h).0, [2, 8, 8], "{view:?}, typed in");
        let db = &h.state().doc.as_ref().unwrap().db;
        assert_eq!(db.field_text(i.big.0, 0, i.amount, 1), "17", "{view:?}");
        h.state_mut().mode = Some(Mode::Preview);
        h.run_steps(3);
        assert_eq!(dots(&h).0, [8, 8, 8], "{view:?}, in Preview");
    }
}

/// The names of the rows, and a table's heading, that are drawn whole.
fn whole(h: &Harness<'_, App>) -> Vec<String> {
    let ours = |t: &str| t.starts_with('r') || t == "Name";
    let texts = h.output().shapes.iter().filter_map(|c| match &c.shape {
        egui::Shape::Text(t) if ours(t.galley.text()) => {
            let r = c.shape.visual_bounding_rect();
            let all = c.clip_rect.expand(0.5).contains_rect(r);
            all.then(|| t.galley.text().to_string())
        }
        _ => None,
    });
    texts.collect()
}

/// List and Table view bring the record made current into sight, whole,
/// between the header and the footer that stay over a list's rows, at any
/// zoom. They stay where the user scrolls, on a click in a row partly in
/// sight, and where a script's Scroll Window puts them.
#[test]
fn the_current_record_comes_into_sight() {
    for (view, zoom) in [View::List, View::Table]
        .into_iter()
        .flat_map(|v| [(v, 100), (v, 150)])
    {
        let (mut app, i) = big(200, 0);
        place(&mut app, (i.big.1, i.name), 0.0);
        if view == View::List {
            let l = app.layout;
            let l = &mut app.doc.as_mut().unwrap().layouts[l];
            for (kind, height) in [(part::HEADER, 30.0), (part::TOP_NAVIGATION, 40.0)] {
                for p in &mut l.parts {
                    p.top += height;
                }
                for o in &mut l.objects {
                    (o.bounds.top, o.bounds.bottom) =
                        (o.bounds.top + height, o.bounds.bottom + height);
                }
                let part = Part {
                    kind,
                    height,
                    ..Default::default()
                };
                l.parts.insert(0, part);
            }
            let end = l.parts.last().map(|p| p.top + p.height);
            l.parts.push(Part {
                kind: part::FOOTER,
                top: end.unwrap(),
                height: 26.0,
                ..Default::default()
            });
        }
        app.win.zoom = zoom;
        let mut h = shown_as(app, view);
        h.run_steps(4);
        let has = |h: &Harness<'_, App>, n: usize| whole(h).contains(&format!("r{n}"));
        let case = format!("{view:?} {zoom} %");
        assert!(has(&h, 0) && !has(&h, 150), "{case}: {:?}", whole(&h));
        for to in [150, 149, 199, 3, 0] {
            h.state_mut().go_to(to);
            h.run_steps(4);
            assert!(has(&h, to), "{case}, record {to}: {:?}", whole(&h));
            // The headings stay.
            let heading = whole(&h).contains(&"Name".to_string());
            assert_eq!(heading, view == View::Table, "{case}: {:?}", whole(&h));
        }
        // A click in the margin of a row that the window's bottom cuts, or
        // the footer.
        h.state_mut().go_to(100);
        h.run_steps(4);
        if zoom == 100 {
            let table = view == View::Table;
            let margin = [tr("Left margin"), views::tv("Row margin")][usize::from(table)];
            let margin = h.get_by_label(margin).rect();
            let low = egui::pos2(margin.center().x, margin.bottom() - 2.0);
            crate::entry_tests::wheel(&mut h, low, -5.0);
            let before = drawn(&h);
            crate::design_kittests::click_at(&mut h, low);
            h.run_steps(4);
            let current = *h.state().current.values().next().unwrap();
            assert_eq!(current, 101, "{case}");
            let at = |all: &[(String, egui::Pos2)]| all.iter().find(|t| t.0 == "r100").unwrap().1;
            assert_eq!(at(&drawn(&h)), at(&before), "{case}");
        }
        crate::entry_tests::wheel(&mut h, egui::pos2(300.0, 400.0), 900.0);
        assert!(!has(&h, 100) && !has(&h, 101), "{case}: {:?}", whole(&h));

        // A script goes to a record, then to the top.
        h.state_mut().go_to(150);
        let front = h.state().win.id;
        let home = (front, fmstore::scripts::SCROLL_HOME);
        h.state_mut().wins.scroll.push(home);
        h.run_steps(4);
        assert!(has(&h, 0) && !has(&h, 150), "{case}: {:?}", whole(&h));
    }
}

/// Back from Form view, another mode or another layout, List and Table
/// view have the current record in sight, even one the user had scrolled
/// away from (FileMaker 26).
#[test]
fn the_current_record_comes_back_into_sight() {
    let mut lost = Vec::new();
    for (view, again) in [(View::List, "View as List"), (View::Table, "View as Table")] {
        let away = [
            "View as Form",
            "Find Mode",
            "Layout Mode",
            "Preview Mode",
            "",
        ];
        for (to, scrolled) in away.iter().flat_map(|to| [(*to, false), (*to, true)]) {
            let (mut app, i) = big(200, 0);
            place(&mut app, (i.big.1, i.name), 0.0);
            let home = app.layout;
            let layouts = &mut app.doc.as_mut().unwrap().layouts;
            let mut other = layouts[home].clone();
            other.id += 1000;
            layouts.push(other);
            let last = layouts.len() - 1;
            let mut h = shown_as(app, view);
            h.run_steps(4);
            h.state_mut().go_to(150);
            h.run_steps(4);
            for _ in 0..if scrolled { 6 } else { 0 } {
                crate::entry_tests::wheel(&mut h, egui::pos2(300.0, 400.0), 900.0);
            }
            let has = |h: &Harness<'_, App>| whole(h).iter().any(|t| t == "r150");
            assert_eq!(has(&h), !scrolled, "{view:?}: {:?}", whole(&h));
            if to.is_empty() {
                h.state_mut().go_to_layout(last);
                h.run_steps(4);
                h.state_mut().go_to_layout(home);
            } else {
                crate::entry_tests::menu(&mut h, tr("View"), tr(to));
                let back = [again, "Browse Mode"][usize::from(to != "View as Form")];
                crate::entry_tests::menu(&mut h, tr("View"), tr(back));
            }
            h.run_steps(4);
            assert_eq!((h.state().view, h.state().mode()), (view, Mode::Browse));
            if !has(&h) {
                lost.push(format!(
                    "{view:?}, {to:?}, scrolled away before: {scrolled}"
                ));
            }
        }
    }
    assert!(lost.is_empty(), "{lost:#?}");
}

/// `bytes` whose layout `l` of occurrence `to` keeps a table for Table view
/// as FileMaker does, as a layout of its own in the layout's node `13`: the
/// heights of its headings and of a row, a field, a width and its own flags
/// per column, and after them the « + », without a field.
fn with_table(
    mut bytes: Vec<u8>,
    (l, to): (u32, u32),
    (head, row): (f64, f64),
    columns: &[(u32, f64, u64)],
) -> Vec<u8> {
    use fmstore::layouts::{self as fl, NewKind, PART_BODY, PART_HEADER, Place};
    let who = fmstore::tables::Author {
        user: "User",
        account: "Admin",
    };
    let (s, to) = (Default::default(), 0x104000 | to);
    let own = fl::create_layout(&mut bytes, "T", to, NewKind::Form, false, None, who, s).unwrap();
    let parts = [(PART_HEADER, 0.0, head), (PART_BODY, head, row)];
    let parts = parts.map(|(kind, top, height)| fl::Part::new(kind, top, height));
    fl::set_parts(&mut bytes, own, &parts, who, s).unwrap();
    let mut left = 0.0;
    for &(f, width, flags) in columns.iter().chain(&[(0, 16.0, 0)]) {
        let b = fl::Bounds {
            top: head,
            left,
            bottom: head + row,
            right: left + width,
        };
        let field = fmstore::scripts::FieldRef {
            occurrence: if f == 0 { 0 } else { to },
            field: f,
        };
        let mut column = fl::field_record(b, field, 0, None);
        column.set(3, fl::Value::Int(fl::OBJ_FLAGS | flags));
        fl::add_object(&mut bytes, own, column, Place::Auto, who, s).unwrap();
        // The next one starts where a hidden one does.
        left += if flags & fl::HIDDEN_COLUMN == 0 {
            width
        } else {
            0.0
        };
    }
    let node = |id| vec![vec![4], vec![5], fmstore::tables::key_number(id).unwrap()];
    let (own, under) = (node(own), [node(l), vec![vec![13]]].concat());
    let items = fmstore::tree::scan_items(&bytes).unwrap();
    let moved = items.into_iter().filter_map(|(mut k, v)| {
        let table = k.full.strip_prefix(&own[..])?;
        // Without what only a layout has: its settings, its theme...
        let list = table.first().map_or(1, |k| k[0]);
        let kept = [1, 3, 5, 7, 10, 21].contains(&list);
        k.full = kept.then(|| [&under[..], table].concat())?;
        Some((k, Some(v)))
    });
    // FileMaker's have an empty list of names too.
    let names = fmstore::tree::ItemKey::marker([&under[..], &[vec![8]]].concat());
    let moved = moved.chain([(names, Some(vec![]))]);
    fmstore::update::commit(&mut bytes, &moved.collect(), s).unwrap();
    bytes
}

/// A file with two records and `fields` on its layout, and that layout.
fn on_a_form(fields: impl Fn(Ids) -> Vec<u32>) -> (Vec<u8>, Ids, u32) {
    let (mut app, i) = big(2, 0);
    for (f, x) in fields(i).into_iter().zip([0.0, 110.0, 220.0]) {
        place(&mut app, (i.big.1, f), x);
    }
    let (at, d) = (app.layout, app.doc.as_mut().unwrap());
    d.db.set_values(i.big.0, 0, &[(i.amount, "42".into())]);
    let l = d.layouts[at].clone();
    let id = l.id;
    *d.db.layouts.iter_mut().find(|x| x.id == id).unwrap() = l;
    crate::design::write_layouts(d).unwrap();
    (d.db.save(&d.file).unwrap(), i, id)
}

/// `bytes` opened, its layout `l` in Table view.
fn opened_on(bytes: Vec<u8>, l: u32) -> Harness<'static, App> {
    let mut app = App::default();
    app.open("Big".into(), bytes);
    let of = &app.doc.as_ref().unwrap().layouts;
    app.layout = of.iter().position(|x| x.id == l).unwrap();
    let mut h = shown_as(app, View::Table);
    h.run_steps(2);
    h
}

/// Table view's columns and rows have the order and the sizes the file
/// keeps, on screen and on paper, without the columns it hides and with
/// those only the table has. A file whose table is damaged still opens, with
/// the form's order and the default sizes.
#[test]
fn table_view_has_the_files_sizes() {
    use fmp12::layouts::setup::{COMFORTABLE, USUAL};
    use fmstore::layouts::{ADDED_COLUMN, HIDDEN_COLUMN};
    let (bytes, i, l) = on_a_form(|i| vec![i.name, i.amount]);
    let kept = |sum| {
        let columns = [
            (i.amount, 40.0, 0),
            (i.total, 90.0, sum),
            (i.name, 200.0, 0),
        ];
        with_table(bytes.clone(), (l, i.big.1), (30.0, 16.0), &columns)
    };
    let opened = |bytes| opened_on(bytes, l);
    let title = |h: &Harness<'_, App>, n| h.get_by_label(n).rect();
    // From the first row's Amount to its Name, and to the second row.
    let steps = |h: &Harness<'_, App>| {
        let texts = drawn(h);
        let at = |v: &str| texts.iter().find(|t| t.0 == v).unwrap().1;
        [at("r0").x - at("42").x, at("r1").y - at("r0").y].map(f32::round)
    };
    // Sum is not on the form (a column that does not say so is left over
    // from when it was).
    assert!(opened(kept(0)).query_by_label("Sum").is_none());
    let h = opened(kept(ADDED_COLUMN));
    assert_eq!(title(&h, "Sum").left(), title(&h, "Amount").right());
    assert_eq!(title(&h, "Sum").right(), title(&h, "Name").left());
    let kept = kept(ADDED_COLUMN | HIDDEN_COLUMN);
    let mut h = opened(kept.clone());
    let (amount, name) = (title(&h, "Amount"), title(&h, "Name"));
    assert_eq!(amount.size(), egui::vec2(40.0, 30.0));
    assert_eq!((name.left(), name.width()), (amount.right(), 200.0));
    assert_eq!(steps(&h), [40.0, 16.0]);
    // The hidden one, once added: in its place, with its width.
    assert!(h.query_by_label("Sum").is_none());
    h.state_mut().views.added.insert(l, vec![i.total]);
    h.run_steps(2);
    let sum = title(&h, "Sum");
    assert_eq!(
        (sum.left(), sum.right()),
        (amount.right(), amount.right() + 90.0)
    );
    assert_eq!(title(&h, "Name").left(), sum.right());
    h.state_mut().views.added.clear();
    // (Comfortable formatting's room above the letters is measured in the
    // file's font, which the tests do not install.)
    let here = h.state().layout;
    let layouts = &mut h.state_mut().doc.as_mut().unwrap().layouts;
    layouts[here].options = USUAL & !COMFORTABLE;
    h.state_mut().mode = Some(Mode::Preview);
    h.run_steps(3);
    // On paper the first cell has a line on its left too.
    assert_eq!(steps(&h), [40.0 - 1.0, 16.0]);
    // A low row does not cut the letters. (A title's room is measured in the
    // screen's font, which the tests do not install.)
    let heading = |t: &str| ["Amount", "Name"].contains(&t);
    let cut = h.output().shapes.iter().filter(|c| match &c.shape {
        egui::Shape::Text(t) if !heading(t.galley.text()) => {
            t.pos.y + t.galley.size().y > c.clip_rect.bottom()
        }
        _ => false,
    });
    assert_eq!(cut.count(), 0);

    let h = opened(in_table(kept, l, &[7], vec![0xFF; 3]));
    let (name, amount) = (title(&h, "Name"), title(&h, "Amount"));
    // On a Mac as high as on paper.
    let layout = h.state().doc.as_ref().unwrap().layouts[h.state().layout].clone();
    let paper = h.state().table_on_paper(i.big.0, &layout);
    let [head, row] = match cfg!(target_os = "macos") {
        true => [0, 1].map(|p| paper.parts[p].height as f32),
        false => [25.0, 22.0],
    };
    assert_eq!(name.size(), egui::vec2(120.0, head));
    assert_eq!((amount.left(), amount.width()), (name.right(), 75.0));
    assert_eq!(steps(&h), [-120.0, row]);
}

/// Where the file keeps no table, the columns are the fields of the form's
/// body, from top to bottom, then from left to right, as in FileMaker Pro
/// 26. A field in the header has none.
#[test]
fn columns_in_the_forms_order() {
    let shown = |header: f64| {
        let (mut app, i) = big(1, 0);
        let places = [
            (i.name, 0.0, 60.0),
            (i.total, 220.0, 32.0),
            (i.amount, 110.0, 32.0),
        ];
        for (f, x, top) in places {
            let b = &mut place(&mut app, (i.big.1, f), x).bounds;
            (b.top, b.bottom) = (top, top + 20.0);
        }
        let part = |kind, top, height| Part {
            kind,
            top,
            height,
            ..Default::default()
        };
        app.doc.as_mut().unwrap().layouts[app.layout].parts = vec![
            part(part::HEADER, 0.0, header),
            part(part::BODY, header, 90.0),
        ];
        let mut h = shown_as(app, View::Table);
        h.run_steps(2);
        columns(&h).into_iter().map(|c| c.0).collect::<Vec<_>>()
    };
    assert_eq!(shown(30.0), ["Amount", "Sum", "Name"]);
    assert_eq!(shown(55.0), ["Name"]);
}

/// `bytes` with `value` at `key` in the table kept for layout `l`.
fn in_table(mut bytes: Vec<u8>, l: u32, key: &[u8], value: Vec<u8>) -> Vec<u8> {
    let node = [vec![4], vec![5], fmstore::tables::key_number(l).unwrap()];
    let key = key.iter().map(|k| vec![*k]);
    let key = node.into_iter().chain([vec![13]]).chain(key).collect();
    let key = fmstore::tree::ItemKey::value(key);
    fmstore::update::put(&mut bytes, key, value, Default::default()).unwrap();
    bytes
}

/// A form of Name, Amount and Sum, the file keeping a table of them.
fn tabled() -> (Vec<u8>, Ids, u32) {
    let (bytes, i, l) = on_a_form(|i| vec![i.name, i.amount, i.total]);
    let columns = [(i.name, 100.0, 0), (i.amount, 60.0, 0), (i.total, 80.0, 0)];
    let bytes = with_table(bytes, (l, i.big.1), (30.0, 16.0), &columns);
    (bytes, i, l)
}

/// The columns on screen, from left to right, and their widths.
fn columns(h: &Harness<'_, App>) -> Vec<(&'static str, f32)> {
    let heading = |n| h.query_by_role_and_label(Role::ColumnHeader, n);
    let rect = |n| Some((n, heading(n)?.rect()));
    let mut all: Vec<_> = ["Name", "Amount", "Sum"]
        .into_iter()
        .filter_map(rect)
        .collect();
    all.sort_by(|a, b| a.1.left().total_cmp(&b.1.left()));
    all.into_iter().map(|(n, r)| (n, r.width())).collect()
}

/// Makes Name 40 wider, puts Sum in front of it and hides Amount, as the
/// mouse does; the columns then.
fn change_columns(h: &mut Harness<'_, App>) -> Vec<(&'static str, f32)> {
    use crate::design_kittests::drag_with;
    let rect = |h: &Harness<'_, App>, n| h.get_by_label(n).rect();
    let edge = rect(h, "Name").right_center();
    let to = edge + egui::vec2(40.0, 0.0);
    drag_with(h, edge, to, egui::Modifiers::NONE);
    let (sum, name) = (rect(h, "Sum").center(), rect(h, "Name").left_center());
    let to = name + egui::vec2(5.0, 0.0);
    drag_with(h, sum, to, egui::Modifiers::NONE);
    h.get_by_label("Amount").click_secondary();
    h.run_steps(2);
    h.get_by_label(views::tv("Hide Field")).click();
    h.run_steps(2);
    columns(h)
}

/// Whether layout `l` says that its table has an order of its own. The file
/// stores no options of such a layout, so FileMaker's usual ones come with it.
fn own_order(h: &Harness<'_, App>, l: u32) -> bool {
    use fmp12::layouts::setup::{TABLE_ORDER, USUAL};
    let all = &h.state().doc.as_ref().unwrap().layouts;
    let l = all.iter().find(|x| x.id == l).unwrap();
    let options = l.options;
    assert!([0, USUAL | TABLE_ORDER].contains(&options), "{options:x}");
    options != 0
}

/// The bytes Save writes.
fn saved(h: &Harness<'_, App>) -> Vec<u8> {
    crate::saved_bytes(h.state().doc.as_ref().unwrap(), None).unwrap()
}

/// A column widened, moved or hidden in Table view is so in the file, which
/// opens with it; shown again, it is in its place, with its width. A layout
/// the file keeps no table of gets one.
#[test]
fn table_view_keeps_its_columns() {
    let (bytes, _, l) = tabled();
    let (plain, _, form) = on_a_form(|i| vec![i.name, i.amount, i.total]);
    for (bytes, l) in [(bytes, l), (plain, form)] {
        let mut h = opened_on(bytes, l);
        let [name, amount, sum] = columns(&h)[..] else {
            panic!("three columns");
        };
        // A press on an edge changes nothing.
        let edge = h.get_by_label("Name").rect().right_center();
        crate::design_kittests::click_at(&mut h, edge);
        assert!(!h.state().dirty);
        // Their order is marked as the table's own once one is moved.
        let to = edge + egui::vec2(10.0, 0.0);
        crate::design_kittests::drag_with(&mut h, edge, to, egui::Modifiers::NONE);
        assert!(h.state().dirty && !own_order(&h, l));
        // (That is no typing in the record.)
        assert!(h.state().editing.is_none());
        let now = [sum, ("Name", name.1 + 50.0)];
        assert_eq!(change_columns(&mut h), now);
        let mut h = opened_on(saved(&h), l);
        assert_eq!(columns(&h), now);
        assert!(own_order(&h, l));
        h.get_by_label("Name").click_secondary();
        h.run_steps(2);
        h.get_by_label(views::tv("Add Field")).click();
        h.run_steps(2);
        h.get_by_label("Amount").click();
        h.run_steps(2);
        let now = [now[0], now[1], amount];
        assert_eq!(columns(&h), now);
        let h = opened_on(saved(&h), l);
        assert_eq!(columns(&h), now);
    }
}

/// Makes `change` in Layout mode, `field`'s object selected, and saves the
/// layout.
fn in_layout_mode(
    h: &mut Harness<'_, App>,
    field: u32,
    change: impl FnOnce(&mut design::Designer),
) {
    let a = h.state_mut();
    a.enter_layout();
    let (ds, d) = (a.designer.as_mut().unwrap(), a.doc.as_mut().unwrap());
    let is = |o: &&LayoutObject| o.field.is_some_and(|x| x.1 == u64::from(field));
    let object = ds.layout.objects.iter().find(is).map(|o| o.id);
    ds.select(object);
    change(ds);
    ds.apply(d);
    a.dirty = true;
    a.finish_layout(design::Then::Exit);
    h.run_steps(3);
}

/// Layout mode, with changes made before Table view's to undo, keeps the
/// columns as Table view left them.
#[test]
fn layout_mode_keeps_table_views_columns() {
    let (bytes, i, l) = tabled();
    let mut h = opened_on(bytes, l);
    in_layout_mode(&mut h, i.name, |ds| ds.add_part(part::FOOTER, None));
    let parts = |h: &Harness<'_, App>| {
        h.state().doc.as_ref().unwrap().layouts[h.state().layout]
            .parts
            .len()
    };
    assert_eq!(parts(&h), 2);
    let now = change_columns(&mut h);
    in_layout_mode(&mut h, i.name, |ds| ds.undo());
    assert_eq!((parts(&h), columns(&h)), (1, now.clone()));
    let h = opened_on(saved(&h), l);
    assert!(columns(&h) == now && own_order(&h, l));
}

/// The fields of the columns Save writes for layout `l`, left to right.
fn written(h: &Harness<'_, App>, l: u32) -> Vec<u32> {
    let columns = fmstore::layouts::table_columns(&saved(h), l).unwrap();
    columns.unwrap().iter().map(|c| c.field.field).collect()
}

/// Moves what is selected from the body to a new header.
fn to_header(ds: &mut design::Designer) {
    let selected = ds.selection();
    ds.add_part(part::HEADER, None);
    ds.select(selected);
    ds.nudge(0.0, -40.0);
}

/// A field moved out of the body takes its column out of the file's table.
#[test]
fn a_field_moved_to_the_header_loses_its_column() {
    let (bytes, i, l) = tabled();
    let mut h = opened_on(bytes, l);
    in_layout_mode(&mut h, i.amount, to_header);
    assert_eq!(written(&h, l), [i.name, i.total]);
}

/// So does one deleted from the form.
#[test]
fn a_field_deleted_from_the_form_loses_its_column() {
    let (bytes, i, l) = tabled();
    let mut h = opened_on(bytes, l);
    in_layout_mode(&mut h, i.amount, |ds| ds.delete_selection());
    assert_eq!(written(&h, l), [i.name, i.total]);
}

/// A field that comes to the body has a column in the file too: the last one
/// where the table has an order of its own, else its place in the form's.
#[test]
fn a_field_that_comes_to_the_body_has_a_column() {
    use fmp12::layouts::setup::TABLE_ORDER;
    let (bytes, i, l) = tabled();
    for (order, now) in [
        (TABLE_ORDER, [i.name, i.total, i.amount]),
        (0, [i.name, i.amount, i.total]),
    ] {
        let mut h = opened_on(bytes.clone(), l);
        in_layout_mode(&mut h, i.amount, |ds| {
            ds.layout.options |= order;
            to_header(ds);
        });
        let mut h = opened_on(saved(&h), l);
        assert_eq!(columns(&h).len(), 2);
        in_layout_mode(&mut h, i.amount, |ds| ds.nudge(0.0, 40.0));
        assert_eq!(written(&h, l), now);
        let shown = |h: &Harness<'_, App>| columns(h).into_iter().map(|c| c.0).collect::<Vec<_>>();
        let last = shown(&h);
        assert_eq!(last, shown(&opened_on(saved(&h), l)));
        assert_eq!(last[2], if order == 0 { "Sum" } else { "Amount" });
    }
}

/// The columns added in *Modify Table View* have no field on the form. They
/// stay when another field leaves the body.
#[test]
fn columns_added_in_modify_table_view_stay() {
    let (bytes, i, l) = on_a_form(|i| vec![i.name, i.amount]);
    let mut h = opened_on(bytes, l);
    button(&mut h, "Modify...");
    button(&mut h, "Add fields");
    press(&mut h, Role::Label, "Sum");
    button(&mut h, "OK");
    button(&mut h, "OK");
    assert_eq!(written(&h, l), [i.name, i.amount, i.total]);
    in_layout_mode(&mut h, i.amount, to_header);
    assert_eq!(written(&h, l), [i.name, i.total]);
    let h = opened_on(saved(&h), l);
    let shown: Vec<_> = columns(&h).into_iter().map(|c| c.0).collect();
    assert_eq!(shown, ["Name", "Sum"]);
}

/// A field that a text in the body merges has a column there, as in
/// FileMaker Pro 26.0.1's own tables. It stays when the field's object goes.
#[test]
fn a_merged_field_keeps_its_column() {
    let (bytes, i, l) = tabled();
    let mut h = opened_on(bytes, l);
    let merged = fmp12::layouts::merge_ref_text(i.big.1, i.total, false);
    in_layout_mode(&mut h, i.total, |ds| {
        let text = LayoutObject {
            id: 900,
            kind: 2,
            text: Some(format!("<<{merged}>>")),
            bounds: ds.layout.objects[0].bounds.clone(),
            ..Default::default()
        };
        ds.layout.objects.push(text);
        ds.delete_selection();
    });
    in_layout_mode(&mut h, i.amount, |ds| ds.delete_selection());
    assert_eq!(written(&h, l), [i.name, i.total]);
}

/// Clicks the `name` of kind `role`. (*Add Fields* is as big as the window
/// under it: a button there covers the other's.)
fn press(h: &mut Harness<'_, App>, role: Role, name: &str) {
    let at = h.query_all_by_role_and_label(role, name).next();
    let at = at.unwrap().rect().center();
    crate::design_kittests::click_at(h, at);
    h.run_steps(2);
}

/// Clicks the button `name`.
fn button(h: &mut Harness<'_, App>, name: &str) {
    press(h, Role::Button, name);
}

/// The fields *Modify Table View* lists, from top to bottom: whether each
/// is ticked and has a lock, and its check box's middle.
fn listed(h: &Harness<'_, App>) -> Vec<(String, bool, bool, egui::Pos2)> {
    let locks: Vec<f32> = h
        .query_all_by_label("🔒")
        .map(|n| n.rect().center().y)
        .collect();
    let row = |n: egui_kittest::Node<'_>| {
        let node = n.accesskit_node();
        let on = node.toggled() == Some(egui::accesskit::Toggled::True);
        let at = n.rect().center();
        (
            node.label().unwrap_or_default(),
            on,
            locks.contains(&at.y),
            at,
        )
    };
    let mut all: Vec<_> = h.query_all_by_role(Role::CheckBox).map(row).collect();
    all.sort_by(|a, b| a.3.y.total_cmp(&b.3.y));
    all
}

/// [`listed`]: the names, « - » before a hidden one, « + » after one that
/// is not on the form.
fn list(h: &Harness<'_, App>) -> Vec<String> {
    let name = |(n, on, lock, _)| {
        let (hidden, added) = (if on { "" } else { "-" }, if lock { "" } else { "+" });
        format!("{hidden}{n}{added}")
    };
    listed(h).into_iter().map(name).collect()
}

/// Ticks or unticks field `name` in *Modify Table View*.
fn tick(h: &mut Harness<'_, App>, name: &str) {
    press(h, Role::CheckBox, name);
}

/// Drags field `name`'s handle in *Modify Table View* to `onto`'s row.
fn drag_row(h: &mut Harness<'_, App>, name: &str, onto: &str) {
    let handle = |n: &str| {
        let row = listed(h).into_iter().find(|r| r.0 == n).unwrap();
        row.3 + egui::vec2(18.0, 0.0)
    };
    let (from, to) = (handle(name), handle(onto));
    crate::design_kittests::drag_with(h, from, to, egui::Modifiers::NONE);
}

/// The toolbar's *Modify...* lists the table's fields. The columns follow
/// what is unticked and moved there; Cancel puts them back, OK keeps them,
/// in the file too, the hidden one in its place.
#[test]
fn modify_table_view_hides_and_moves_columns() {
    let (bytes, _, l) = tabled();
    let mut h = opened_on(bytes, l);
    let was = columns(&h);
    let (name, amount, sum) = (was[0], was[1], was[2]);
    for end in ["Cancel", "OK"] {
        button(&mut h, "Modify...");
        assert_eq!(list(&h), ["Name", "Amount", "Sum"]);
        tick(&mut h, "Amount");
        assert_eq!(columns(&h), [name, sum]);
        drag_row(&mut h, "Sum", "Name");
        assert_eq!(columns(&h), [sum, name]);
        assert_eq!(list(&h), ["Sum", "Name", "-Amount"]);
        assert!(!h.state().dirty, "changed before {end}");
        button(&mut h, end);
        if end == "Cancel" {
            assert_eq!(columns(&h), was);
            assert!(!h.state().dirty);
        }
    }
    assert_eq!(columns(&h), [sum, name]);
    assert!(own_order(&h, l));
    let mut h = opened_on(saved(&h), l);
    assert_eq!(columns(&h), [sum, name]);
    button(&mut h, "Modify...");
    assert_eq!(list(&h), ["Sum", "Name", "-Amount"]);
    // OK alone changes nothing.
    button(&mut h, "OK");
    assert!(!h.state().dirty);
    button(&mut h, "Modify...");
    drag_row(&mut h, "Amount", "Name");
    tick(&mut h, "Amount");
    button(&mut h, "OK");
    let now = [sum, amount, name];
    assert_eq!(columns(&h), now);
    assert_eq!(columns(&opened_on(saved(&h), l)), now);
}

/// *Add Fields* gives a field that is not on the form a column, in the file
/// too. The bin takes it away again, but none of the form's.
#[test]
fn modify_table_view_adds_and_removes_fields() {
    let (bytes, _, l) = on_a_form(|i| vec![i.name, i.amount]);
    let mut h = opened_on(bytes, l);
    let on = |h: &Harness<'_, App>, name: &str| {
        let node = h.get_by_role_and_label(Role::Button, name);
        !node.accesskit_node().is_disabled()
    };
    let select = |h: &mut Harness<'_, App>, name: &str| press(h, Role::Label, name);
    button(&mut h, "Modify...");
    assert_eq!(list(&h), ["Name", "Amount"]);
    select(&mut h, "Name");
    assert!(!on(&h, "Remove fields"));
    button(&mut h, "Add fields");
    select(&mut h, "Sum");
    button(&mut h, "OK");
    assert_eq!(list(&h), ["Name", "Amount", "Sum+"]);
    assert!(on(&h, "Remove fields"));
    drag_row(&mut h, "Sum", "Amount");
    tick(&mut h, "Name");
    button(&mut h, "OK");
    let names = |h: &Harness<'_, App>| columns(h).iter().map(|c| c.0).collect::<Vec<_>>();
    assert_eq!(names(&h), ["Sum", "Amount"]);
    let mut h = opened_on(saved(&h), l);
    assert_eq!(names(&h), ["Sum", "Amount"]);
    button(&mut h, "Modify...");
    assert_eq!(list(&h), ["-Name", "Sum+", "Amount"]);
    select(&mut h, "Sum");
    button(&mut h, "Remove fields");
    assert_eq!(names(&h), ["Amount"]);
    button(&mut h, "OK");
    let mut h = opened_on(saved(&h), l);
    button(&mut h, "Modify...");
    assert_eq!(list(&h), ["-Name", "Amount"]);
}

/// New Layout/Report's *Table* makes a layout with nothing on its form, in
/// Table view only. *Modify Table View* and *Add Fields* open on it at once,
/// and the fields picked are its columns, in the file too.
#[test]
fn a_new_table_layout_asks_for_its_columns() {
    let (bytes, _, l) = on_a_form(|i| vec![i.name, i.amount]);
    let mut h = opened_on(bytes, l);
    let a = h.state_mut();
    a.enter_layout();
    let ds = a.designer.as_mut().unwrap();
    ds.open_new_layout(a.doc.as_ref().unwrap());
    h.run_steps(3);
    button(&mut h, "Computer");
    press(&mut h, Role::RadioButton, "Table");
    button(&mut h, "Finish");
    press(&mut h, Role::Label, "Amount");
    button(&mut h, "OK");
    button(&mut h, "Add fields");
    press(&mut h, Role::Label, "Name");
    button(&mut h, "OK");
    assert_eq!(list(&h), ["Amount+", "Name+"]);
    button(&mut h, "OK");
    let new = |h: &Harness<'_, App>| {
        let a = h.state();
        a.doc.as_ref().unwrap().layouts[a.layout].clone()
    };
    let id = new(&h).id;
    assert!(id != l && h.state().mode() == Mode::Browse);
    for h in [&h, &opened_on(saved(&h), id)] {
        assert_eq!(columns(h), [("Amount", 120.0), ("Name", 120.0)]);
        let greyed = |view| {
            let view = h.get_by_role_and_label(Role::Button, view);
            view.accesskit_node().is_disabled()
        };
        let views = ["Form View", "List View", "Table View"].map(greyed);
        assert_eq!(views, [true, true, false]);
        let new = new(h);
        assert!(new.objects.is_empty());
        assert_eq!(new.options, fmp12::layouts::setup::TABLE_ONLY);
        // Its theme is the other layout's.
        let all = &h.state().doc.as_ref().unwrap().layouts;
        assert_eq!(new.theme, all.iter().find(|x| x.id == l).unwrap().theme);
    }
}

/// Where the file cannot keep them, the columns are as the user puts them
/// until it closes, and nothing in the file changes: a table of a form
/// BaseCraft does not know, a read-only file, an account that may not
/// change layouts.
#[test]
fn columns_the_file_does_not_keep() {
    let (bytes, _, l) = tabled();
    let unknown = in_table(bytes.clone(), l, &[9], vec![1]);
    type Change = fn(&mut App);
    let cases: [(Vec<u8>, Change); 3] = [
        (unknown, |_| {}),
        (bytes.clone(), |a| {
            a.doc.as_mut().unwrap().db.access.read_only = true
        }),
        (bytes, |a| crate::ui_tests::restrict(a, |_| {})),
    ];
    for (n, (bytes, change)) in cases.into_iter().enumerate() {
        let mut h = opened_on(bytes, l);
        change(h.state_mut());
        h.run_steps(2);
        let was = saved(&h);
        let widths = columns(&h);
        let width = |n| widths.iter().find(|c| c.0 == n).unwrap().1;
        let now = [("Sum", width("Sum")), ("Name", width("Name") + 40.0)];
        assert_eq!(change_columns(&mut h), now, "case {n}");
        button(&mut h, "Modify...");
        tick(&mut h, "Sum");
        tick(&mut h, "Amount");
        button(&mut h, "OK");
        let now = [now[1], ("Amount", width("Amount"))];
        assert_eq!(columns(&h), now, "case {n}");
        assert!(!h.state().dirty && saved(&h) == was, "case {n}");
    }
}

/// The names of the headings on screen, from left to right.
fn headings(h: &Harness<'_, App>) -> Vec<String> {
    let heading = |n: egui_kittest::Node<'_>| {
        let name = n.accesskit_node().label().unwrap_or_default();
        (n.rect().left(), name)
    };
    let all = h.query_all_by_role(Role::ColumnHeader);
    let mut all: Vec<_> = all.map(heading).collect();
    all.sort_by(|a, b| a.0.total_cmp(&b.0));
    all.into_iter().map(|x| x.1).collect()
}

/// The names of table `Big`'s fields.
fn fields(h: &Harness<'_, App>) -> Vec<String> {
    let db = &h.state().doc.as_ref().unwrap().db;
    db.tables[0].fields.iter().map(|f| f.name.clone()).collect()
}

/// The name being typed in a heading, and where.
fn naming(h: &Harness<'_, App>) -> Option<(String, egui::Rect)> {
    let at = h.query_by_role_and_label(Role::TextInput, "Field Name")?;
    Some((at.accesskit_node().value().unwrap_or_default(), at.rect()))
}

/// Types `text` over what is selected, then `key`.
fn keyed(h: &mut Harness<'_, App>, text: &str, key: egui::Key) {
    h.event(egui::Event::Text(text.into()));
    h.run_steps(1);
    h.key_press(key);
    h.run_steps(3);
}

/// Table view's « + » makes a field at once, its name « Field » and its
/// number selected in the heading of a new last column; Escape keeps both.
/// The file's table has the column, whether or not the preference puts the
/// field on the form too, where its label keeps that name.
#[test]
fn a_tables_plus_makes_a_field() {
    let (plain, _, form) = on_a_form(|i| vec![i.name, i.amount, i.total]);
    let (bytes, _, l) = tabled();
    let place = |on| crate::prefs::set_flag("add_fields_to_layout", on);
    for (bytes, l, placed) in [
        (bytes.clone(), l, true),
        (bytes, l, false),
        (plain, form, true),
    ] {
        place(placed);
        let mut h = opened_on(bytes, l);
        let end = h.get_by_label("Sum").rect().right();
        button(&mut h, "Create Field");
        assert!(h.state().manage_db.is_none());
        let (name, at) = naming(&h).unwrap();
        assert_eq!(name, "Field 9");
        assert_eq!(
            (at.left().round(), at.width().round()),
            (end.round(), 120.0)
        );
        h.key_press(egui::Key::Escape);
        h.run_steps(2);
        let now = ["Name", "Amount", "Sum", "Field 9", "Seat", "Row"];
        assert_eq!(
            (naming(&h), &headings(&h)[..]),
            (None, &strings(&now[..4])[..])
        );
        button(&mut h, "Create Field");
        keyed(&mut h, "Seat", egui::Key::Tab);
        keyed(&mut h, "Row", egui::Key::Enter);
        assert_eq!((naming(&h), headings(&h)), (None, strings(&now)));
        // (That is no typing in the record.)
        assert!(h.state().dirty && h.state().editing.is_none());
        let bytes = saved(&h);
        let kept = fmstore::layouts::table_columns(&bytes, l).unwrap();
        assert_eq!(kept.unwrap().len(), now.len());
        let h = opened_on(bytes, l);
        assert_eq!((headings(&h), fields(&h)), (strings(&now), strings(&now)));
        assert!(own_order(&h, l));
        let form = &h.state().doc.as_ref().unwrap().layouts[h.state().layout];
        let added = form.table.columns.iter().map(|c| c.added);
        assert!(added.eq((0..6).map(|n| n > 2 && !placed)));
        let labels = form
            .objects
            .iter()
            .filter_map(|o| Some((o.bounds.top, o.text.as_ref()?)));
        let mut labels: Vec<_> = labels.collect();
        labels.sort_by(|a, b| a.0.total_cmp(&b.0));
        let labels: Vec<_> = labels.into_iter().map(|l| l.1.clone()).collect();
        let new = ["Field 9", "Field 10", "Field 11"];
        assert_eq!(labels, strings(if placed { &new } else { &[] }));
    }
    place(true);
}

fn strings(all: &[&str]) -> Vec<String> {
    all.iter().map(|s| (*s).into()).collect()
}

/// The number in a new field's name is the one the field has in the file,
/// where a field that is gone keeps its own, or the next that is free.
#[test]
fn a_tables_new_field_has_its_number() {
    let (bytes, i, l) = tabled();
    let mut h = opened_on(bytes, l);
    let d = h.state_mut().doc.as_mut().unwrap();
    let (t, spec) = (i.big.0, FieldSpec::new("Old", DataType::Text));
    let old = d.db.add_field(&mut d.file, t, &spec).unwrap();
    d.db.delete_field(&mut d.file, t, old).unwrap();
    h.run_steps(2);
    button(&mut h, "Create Field");
    assert_eq!(naming(&h).unwrap().0, format!("Field {}", old + 1));
    keyed(&mut h, &format!("field {}", old + 2), egui::Key::Tab);
    assert_eq!(naming(&h).unwrap().0, format!("Field {}", old + 3));
}

/// A table wider than its form and the window scrolls sideways: the new
/// column comes into sight.
#[test]
fn a_tables_new_column_comes_into_sight() {
    let (bytes, _, l) = tabled();
    let mut h = opened_on(bytes, l);
    let window = h.ctx.content_rect().right();
    let form = &h.state().doc.as_ref().unwrap().layouts[h.state().layout];
    assert!((form.width as f32) < window - 20.0);
    let edge = h.get_by_label("Sum").rect().right_center();
    let plus = h.get_by_label("Create Field").rect().right();
    let to = edge + egui::vec2(window - plus - 5.0, 0.0);
    crate::design_kittests::drag_with(&mut h, edge, to, egui::Modifiers::NONE);
    button(&mut h, "Create Field");
    h.run_steps(30);
    let (name, at) = naming(&h).unwrap();
    assert!(name == "Field 9" && at.right() <= window, "{at:?}");
}

/// A double-click on a heading renames its field. Tab goes on to the next
/// heading, after the last one to a new field's, and Shift+Tab goes back.
#[test]
fn a_tables_headings_rename_fields() {
    use egui::Key;
    let (bytes, _, l) = tabled();
    let mut app = App::default();
    app.open("Big".into(), bytes);
    app.layout = {
        let all = &app.doc.as_ref().unwrap().layouts;
        all.iter().position(|x| x.id == l).unwrap()
    };
    let mut h = crate::ui_tests::harness_dt(app, 0.05);
    h.run_steps(1);
    h.state_mut().view = View::Table;
    h.run_steps(3);
    let name = |h: &Harness<'_, App>| naming(h).map(|n| n.0);
    let at = h.get_by_label("Name").rect().center();
    crate::design_kittests::double_click(&mut h, at);
    assert_eq!(name(&h).as_deref(), Some("Name"));
    // The first click sorts, the second does not reverse it.
    let sorted = |c: &egui::epaint::ClippedShape| matches!(&c.shape, egui::Shape::Text(t) if t.galley.text() == "Name ▲");
    assert!(h.output().shapes.iter().any(sorted));
    keyed(&mut h, "Person", Key::Tab);
    assert_eq!(name(&h).as_deref(), Some("Amount"));
    h.key_press_modifiers(egui::Modifiers::SHIFT, Key::Tab);
    h.run_steps(3);
    assert_eq!(name(&h).as_deref(), Some("Person"));
    // The same name again is not refused.
    keyed(&mut h, "Person", Key::Tab);
    keyed(&mut h, "Fee", Key::Tab);
    assert_eq!(name(&h).as_deref(), Some("Sum"));
    h.key_press(Key::Tab);
    h.run_steps(3);
    assert_eq!(name(&h).as_deref(), Some("Field 9"));
    keyed(&mut h, "Seat", Key::Escape);
    assert_eq!(name(&h), None);
    let now = strings(&["Person", "Fee", "Sum", "Field 9"]);
    assert_eq!(headings(&h), now);
    let h = opened_on(saved(&h), l);
    assert_eq!((headings(&h), fields(&h)), (now.clone(), now));
}

/// A name given in a heading follows Manage Database's rules. After Tab or
/// Return one that is refused stays there, selected, once its message is
/// closed; after a click elsewhere, or a shortcut that leaves the record,
/// the field keeps the name it had, and no message shows.
#[test]
fn a_tables_headings_refuse_what_manage_database_refuses() {
    use egui::Key;
    let (bytes, _, l) = tabled();
    let mut h = opened_on(bytes, l);
    let last = |h: &Harness<'_, App>| fields(h).pop().unwrap();
    button(&mut h, "Create Field");
    let taken = "The name “Amount” is already in use. Please enter a unique name.";
    for (name, key, why) in [
        ("Amount", Key::Tab, taken),
        ("", Key::Enter, crate::manage_db::empty_name_message()),
    ] {
        if name.is_empty() {
            h.key_press(Key::Delete);
            h.run_steps(1);
        }
        keyed(&mut h, name, key);
        assert!(h.query_by_label(why).is_some(), "{name:?}");
        button(&mut h, "OK");
        assert_eq!(naming(&h).map(|n| n.0).as_deref(), Some(name));
        assert_eq!(last(&h), "Field 9");
    }
    for (answer, name) in [("Cancel", "Field 9"), ("OK", "Fee+1")] {
        keyed(&mut h, "Fee+1", Key::Enter);
        assert!(h.query_by_label_contains("Continue anyway?").is_some());
        button(&mut h, answer);
        assert_eq!(naming(&h).is_some(), answer == "Cancel");
        assert_eq!(last(&h), name);
    }
    let records = |h: &Harness<'_, App>| {
        let db = &h.state().doc.as_ref().unwrap().db;
        db.tables[0].records.len()
    };
    let n = records(&h);
    for (typed, by_click, name) in [
        ("Amount", true, "Field 10"),
        ("Amount", false, "Field 11"),
        ("Seat", false, "Seat"),
    ] {
        button(&mut h, "Create Field");
        h.event(egui::Event::Text(typed.into()));
        h.run_steps(1);
        if by_click {
            let below = h.get_by_label("Create Field").rect().center() + egui::vec2(0.0, 300.0);
            crate::design_kittests::click_at(&mut h, below);
        } else {
            h.key_press_modifiers(egui::Modifiers::COMMAND, Key::N);
        }
        h.run_steps(4);
        assert_eq!((naming(&h), last(&h)), (None, name.to_owned()));
        assert!(h.state().messages.is_empty(), "{name}");
    }
    assert_eq!(records(&h), n + 2);
}

/// Only an account that may change the file's fields names one in Table
/// view. The « + »'s menu, for every account, shows a hidden one again.
#[test]
fn a_tables_plus_and_who_may_use_it() {
    let (bytes, _, l) = tabled();
    let mut h = opened_on(bytes, l);
    let was = columns(&h);
    h.get_by_label("Amount").click_secondary();
    h.run_steps(2);
    h.get_by_label(views::tv("Hide Field")).click();
    h.run_steps(2);
    assert_eq!(headings(&h), ["Name", "Sum"]);
    h.get_by_label("Create Field").click_secondary();
    h.run_steps(2);
    h.get_by_label("Amount").click();
    h.run_steps(2);
    assert_eq!(columns(&h), was);
    crate::ui_tests::restrict(h.state_mut(), |_| {});
    h.run_steps(2);
    button(&mut h, "Create Field");
    assert!(h.query_by_label(crate::security_ui::denied()).is_some());
    assert!(naming(&h).is_none() && h.state().manage_db.is_none());
}

/// The table in the file has the columns given, its lists in step with
/// them as FileMaker writes them, and the rest as it was: with the columns
/// it had, it is the same again. One BaseCraft does not know stays as it is.
#[test]
fn a_tables_columns_in_the_file() {
    use fmstore::layouts as fl;
    use fmstore::tree::{ItemKey, ItemKind};
    let (bytes, i, l) = tabled();
    let set = |bytes: &[u8], columns: &[fl::TableColumn]| with_columns(bytes, l, columns);
    let key = |n| fmstore::tables::key_number(n).unwrap();
    let layout = [vec![4], vec![5], key(l)];
    // The table's items, or the others but the layout's last change (`FC`,
    // how often, `FC01` and `FC02`, by whom).
    let items = |bytes: &[u8], table: bool| -> BTreeMap<ItemKey, Vec<u8>> {
        let list = |k: &ItemKey| Some(k.full.strip_prefix(&layout[..])?.first()?[0]);
        let all = fmstore::tree::scan_items(bytes).unwrap().into_iter();
        let all = all.filter(|(k, _)| (list(k) == Some(13)) == table);
        all.filter(|(k, _)| list(k) != Some(0xFC)).collect()
    };
    let was = fl::table_columns(&bytes, l).unwrap().unwrap();
    let mut now = vec![was[2], was[0], was[1]];
    now[1].width = 140.0;
    now[2].hidden = true;
    let changed = set(&bytes, &now);
    assert_eq!(fl::table_columns(&changed, l).unwrap(), Some(now));
    // Where each column starts: Sum, Name, then the « + », Amount being the
    // third in the stacking order.
    let table = items(&changed, true);
    let list = |n: u8| {
        let of = table.iter().filter(|(k, _)| k.kind == ItemKind::Value);
        let of = of.filter(move |(k, _)| k.full[4] == [n]);
        of.map(|(k, v)| (k.full[5..].to_vec(), v.clone()))
    };
    let starts: Vec<_> = list(10).map(|(k, _)| k[0].clone()).collect();
    let start = |left: u16, n: u16| [30, left, n].map(u16::to_be_bytes).concat();
    assert_eq!(starts, [start(0, 0), start(80, 1), start(220, 3)]);
    let tabs: Vec<_> = list(21).map(|(_, v)| v).collect();
    let spatial: Vec<_> = list(10).map(|(_, v)| v).collect();
    assert_eq!((tabs.len(), &tabs), (3, &spatial));
    let fields: Vec<_> = list(1).map(|(k, _)| k[1].clone()).collect();
    assert_eq!(fields, [key(0), key(i.name), key(i.total)]);
    assert!(items(&changed, false) == items(&bytes, false));
    assert!(items(&set(&changed, &was), true) == items(&bytes, true));

    for odd in [
        in_table(bytes.clone(), l, &[7], vec![0xFF; 3]),
        in_table(bytes, l, &[9], vec![1]),
    ] {
        assert_eq!(fl::table_columns(&odd, l).unwrap(), None);
        let mut hide = was.clone();
        hide[0].hidden = true;
        assert!(set(&odd, &hide) == odd);
    }
}

/// `bytes` with `columns` in the table of layout `l`.
fn with_columns(bytes: &[u8], l: u32, columns: &[fmstore::layouts::TableColumn]) -> Vec<u8> {
    let (mut out, s) = (bytes.to_vec(), Default::default());
    let who = fmp12::save::AUTHOR;
    fmstore::layouts::set_table_columns(&mut out, l, columns, (30.0, 16.0), who, s).unwrap();
    out
}

/// A column the file's table lacks is made there like its field on the form,
/// the one in front, with all its repetitions, or marked as added; a layout
/// without a table gets one. A column that is not given goes.
#[test]
fn a_tables_new_columns_in_the_file() {
    use fmstore::layouts::{self as fl, DISPLAY_POPUP};
    let (mut bytes, i, l) = on_a_form(|i| vec![i.name, i.amount]);
    let field = |field| fmstore::scripts::FieldRef {
        occurrence: 0x104000 | i.big.1,
        field,
    };
    let at = fl::Bounds {
        top: 0.0,
        left: 0.0,
        bottom: 20.0,
        right: 90.0,
    };
    let menu = fl::field_record(at, field(i.name), DISPLAY_POPUP, Some(i.list));
    let (who, s) = (fmp12::save::AUTHOR, Default::default());
    fl::add_object(&mut bytes, l, menu, fl::Place::Auto, who, s).unwrap();
    let column = |(f, width)| fl::TableColumn {
        field: field(f),
        width,
        hidden: false,
    };
    let all = [(i.name, 100.0), (i.amount, 60.0), (i.total, 80.0)].map(column);
    assert_eq!(fl::table_columns(&bytes, l).unwrap(), Some(vec![]));
    let mut table = with_columns(&bytes, l, &all[1..]);
    assert_eq!(fl::table_columns(&table, l).unwrap(), Some(all[1..].into()));
    for columns in [&all[..], &all[..1], &[], &all[..]] {
        table = with_columns(&table, l, columns);
        assert_eq!(fl::table_columns(&table, l).unwrap(), Some(columns.into()));
        let view = fl::read_layout_catalog(&table).unwrap().tables.remove(&l);
        let view = view.unwrap();
        let heights = |p: &fl::Part| (p.top(), p.height());
        let parts: Vec<_> = view.parts.iter().map(heights).collect();
        assert_eq!(parts, [(Some(0.0), Some(30.0)), (Some(30.0), Some(16.0))]);
        // The layout says them too: a row's, then the headings'.
        let own = fl::read_layouts(&table).unwrap().remove(&l).unwrap().props;
        let own = fl::Block::decode(&own.unwrap()).unwrap();
        assert_eq!([13, 14].map(|n| own.float(n)), [Some(16.0), Some(30.0)]);
        // The « + » too.
        assert_eq!(view.objects.objects.len(), columns.len() + 1);
        for o in view.objects.objects.iter() {
            let f = o.field.unwrap();
            let (display, repetitions, added) = match f.field.field {
                x if x == i.name => (DISPLAY_POPUP, u64::MAX, false),
                x if x == i.amount => (0, u64::MAX, false),
                x => (0, 1, x == i.total),
            };
            let is = (f.display, f.repetitions, o.flags & fl::ADDED_COLUMN != 0);
            assert_eq!(is, (Some(display), Some(repetitions), added), "{f:?}");
            assert!(f.field.field != 0 || f.flags == Some(0));
        }
    }
}

/// Table view's headings stay in place while the rows scroll under them:
/// no row is drawn over a heading, and a click there is on the heading.
#[test]
fn a_tables_headings_stay() {
    let (mut app, i) = big(200, 0);
    place(&mut app, (i.big.1, i.name), 0.0);
    place(&mut app, (i.big.1, i.amount), 110.0);
    let mut h = shown_as(app, View::Table);
    h.run_steps(3);
    let title = |h: &Harness<'_, App>| h.get_by_label("Name").rect();
    let at = title(&h);
    // Two rows and a half: the third is cut by the headings.
    crate::entry_tests::wheel(&mut h, at.center(), -55.0);
    assert_eq!(title(&h), at);
    let rows: Vec<_> = (h.output().shapes.iter())
        .filter(|c| matches!(&c.shape, egui::Shape::Text(t) if t.galley.text().starts_with('r')))
        .map(|c| c.clip_rect.intersect(c.shape.visual_bounding_rect()))
        .collect();
    assert!(!names(&h).contains(&"r1".into()), "{:?}", names(&h));
    assert!(
        rows.iter().all(|r| !r.intersects(at.shrink(1.0))),
        "{rows:?}"
    );

    crate::design_kittests::click_at(&mut h, at.center());
    h.run_steps(2);
    let sorted = drawn(&h).into_iter().any(|t| t.0 == "Name \u{25B2}");
    let record = *h.state().current.values().next().unwrap();
    assert_eq!((sorted, record), (true, 0));
}

/// Enter Preview Mode counts the pages Preview shows: in Table view the
/// table's, not the layout's.
#[test]
fn a_script_counts_a_tables_pages() {
    use fmp12::scripts::{Step, StepParams, id};
    let (mut app, i) = big(50, 0);
    place(&mut app, (i.big.1, i.name), 10.0);
    let at = app.layout;
    let d = app.doc.as_mut().unwrap();
    d.layouts[at].parts[0].height = 300.0;
    d.db.layouts.clone_from(&d.layouts);
    let mut h = shown_as(app, View::Form);
    for (view, pages) in [(View::Form, 25), (View::Table, 2)] {
        h.state_mut().mode = Some(Mode::Browse);
        h.state_mut().view = view;
        h.run_steps(2);
        let mut step = Step::new(id::ENTER_PREVIEW_MODE);
        step.params = StepParams::Mode { pause: false };
        h.state_mut().start_run(move |e, x| e.start_step(x, &step));
        assert_eq!(h.state().pages, pages, "{view:?}, by the script");
        h.run_steps(2);
        assert_eq!(h.state().pages, pages, "{view:?}, by Preview");
    }
}

/// Preview lays its pages out once.
#[test]
fn preview_lays_the_pages_out_once() {
    let (mut app, i) = big(4000, 0);
    place(&mut app, (i.big.1, i.name), 10.0);
    // A sub-summary by name: as many groups as records.
    let l = &mut app.doc.as_mut().unwrap().layouts[app.layout];
    l.parts.push(Part {
        id: 2,
        kind: part::TRAILING_SUB_SUMMARY,
        top: 24.0,
        height: 10.0,
        break_field: Some((i.big.1, i.name)),
        ..Default::default()
    });
    app.last_sort
        .insert(app.on(i.big.0), vec![(i.name, Order::Ascending).into()]);
    app.sorted.insert(app.on(i.big.0), true);
    app.mode = Some(Mode::Preview);
    let (first, mut h) = reads(|| shown_as(app, View::Form));
    let work = idle(&mut h);
    assert!(first >= 4000 && work < 200, "{first} then {work}");
    let pages = h.state().pages;
    // Another found set: laid out again.
    let o = h.state().on(i.big.0);
    h.state_mut().found.insert(o, (0..100).collect());
    h.run_steps(2);
    assert!(h.state().pages < pages);
    // Table view's rows too, once.
    h.state_mut().found.insert(o, (0..4000).collect());
    h.state_mut().view = View::Table;
    let work = idle(&mut h);
    let pages = h.state().pages;
    assert!(pages > 50 && work < 200, "{pages} {work}");
}

/// Merge fields, conditional formats and GetSummary calculations on a
/// summary show the found set's, worked out once for all the rows; a
/// change of the data, a find and a sort show at once.
#[test]
fn rows_with_summaries_read_the_table_once() {
    let run = |n: usize| {
        let (mut app, i, group, part) = grouped(n, 0);
        let names = fmp12::calc::FileNames::load(&app.doc.as_ref().unwrap().file).unwrap();
        let hot = fmp12::calc::compile("Sum = 1234", i.big.1, &names).unwrap();
        place(&mut app, (i.big.1, part), 10.0);
        let o = place(&mut app, (i.big.1, i.total), 120.0);
        (o.kind, o.field) = (fmp12::layouts::kind::TEXT, None);
        o.text = Some("all <<Sum>>".into());
        o.conditions = vec![condition(Some(hot.tokens))];
        let mut h = shown_as(app, View::List);
        let work = idle(&mut h);
        (work, h, i, group)
    };
    let (few, ..) = run(1300);
    let (many, mut h, i, group) = run(20_000);
    assert!(many < 2 * few + 50, "{few} then {many}");
    let shows = |h: &mut Harness<'_, App>, of: &str, text: &str| {
        h.run_steps(2);
        let all = drawn(h);
        let n = |s: &str| all.iter().filter(|t| t.0 == s).count();
        assert!(n(of) >= 20 && n(text) >= 20, "{of}, {text}: {all:?}");
    };
    shows(&mut h, "120", "all 20000");
    let d = h.state_mut().doc.as_mut().unwrap();
    d.db.set_values(i.big.0, 5, &[(i.amount, "11".into())]);
    shows(&mut h, "130", "all 20010");
    let o = h.state().on(i.big.0);
    h.state_mut().found.insert(o, (100..1334).collect());
    shows(&mut h, "20", "all 1234");
    // The condition holds: bold, in another font.
    let d = h.state().doc.as_ref().unwrap();
    let o = d.layouts[h.state().layout].objects.last().unwrap();
    let found: Vec<usize> = (100..1334).collect();
    for (records, bold) in [(&found[..], true), (&found[1..], false)] {
        let sort = &[(group, Order::Ascending).into()];
        let table = i.big.0;
        let set = engine::FoundSet {
            table,
            records,
            sort,
        };
        let c = objects::context(table, i.big.1, Some(200), Some(set));
        let style = print::objects::conditional_style(&d.db, o, &calc::Value::empty(), c);
        assert_eq!(style != o.style_raw, bold);
    }
    // Unsorted: GetSummary is empty.
    let app = h.state_mut();
    app.last_sort.clear();
    app.sorted.clear();
    h.run_steps(2);
    let all = drawn(&h);
    assert!(all.iter().any(|t| t.0 == "all 1234"));
    assert!(!all.iter().any(|t| t.0 == "20"), "{all:?}");
}

/// An open drop-down list of many values draws the rows in sight, the
/// field's value among them; typing goes to a value, Enter and a click
/// pick one.
#[test]
fn an_open_list_draws_the_rows_in_sight() {
    let (mut app, i) = big(20_000, 0);
    let o = place(&mut app, (i.big.1, i.name), 10.0);
    (o.display, o.value_list) = (1, Some(i.list));
    let on = app.on(i.big.0);
    app.current.insert(on, 777);
    let mut h = shown_as(app, View::Form);
    h.state_mut().current.insert(on, 777);
    h.run_steps(2);
    fn combo(h: &Harness<'_, App>) -> egui::Rect {
        let all = h.query_all_by_role(Role::TextInput).map(|n| n.rect());
        all.max_by(|a, b| a.top().total_cmp(&b.top())).unwrap()
    }
    let open = |h: &mut Harness<'_, App>| {
        // A click in the field opens it.
        let at = combo(h).center();
        crate::journey_tests::press(h, at);
        h.run_steps(3);
    };
    // The rows in the tree, and those in sight.
    let rows = |h: &Harness<'_, App>| -> Vec<(String, egui::Rect)> {
        let below = combo(h).bottom();
        let all = h.root().query_all(egui_kittest::kittest::by());
        all.filter_map(|n| Some((n.accesskit_node().label()?, n.rect())))
            .filter(|(l, r)| l[1..].parse::<u32>().is_ok() && l.starts_with('r') && r.top() > below)
            .collect()
    };
    let has = |h: &Harness<'_, App>, v: &str| rows(h).iter().any(|r| r.0 == v);
    let value = |h: &Harness<'_, App>| {
        let d = h.state().doc.as_ref().unwrap();
        d.db.value(i.big.0, 777, i.name).to_text()
    };
    assert_eq!(value(&h), "r777");
    // Closed, the list is not even read when the data changes.
    let d = h.state_mut().doc.as_mut().unwrap();
    d.db.set_values(i.big.0, 9, &[(i.amount, "2".into())]);
    let (work, ()) = reads(|| h.run_steps(2));
    assert!(work < 500, "{work} values read");

    open(&mut h);
    let n = rows(&h).len();
    assert!((5..60).contains(&n), "{n} rows drawn");
    assert!(has(&h, "r777"), "{:?}", rows(&h));
    for c in ["R", "1", "9", "9", "9", "9"] {
        h.event(egui::Event::Text(c.into()));
    }
    h.run_steps(5);
    assert!(has(&h, "r19999") && !has(&h, "r777"), "{:?}", rows(&h));
    h.key_press(egui::Key::ArrowDown);
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    // In the list's order: r19999, r2, r20.
    assert_eq!(value(&h), "r2");
    assert!(rows(&h).is_empty());

    open(&mut h);
    let at = rows(&h).into_iter().find(|r| r.0 == "r20").unwrap().1;
    crate::journey_tests::press(&mut h, at.center());
    h.run_steps(2);
    assert_eq!(value(&h), "r20");
    assert!(rows(&h).is_empty());
    // A value just entered is in the list.
    let d = h.state_mut().doc.as_mut().unwrap();
    d.db.set_values(i.big.0, 3, &[(i.name, "r199990".into())]);
    open(&mut h);
    for c in ["r", "1", "9", "9", "9", "9", "0"] {
        h.event(egui::Event::Text(c.into()));
    }
    h.run_steps(5);
    assert!(has(&h, "r199990"), "{:?}", rows(&h));
}

/// Times to compare two versions of the program with:
/// `cargo test -p basecraft --release large_timings -- --ignored --nocapture`
#[test]
#[ignore = "timing; run with --release --ignored --nocapture"]
#[allow(clippy::print_stdout)]
fn large_timings() {
    for (view, mode) in [
        (View::Form, Mode::Browse),
        (View::List, Mode::Browse),
        (View::Table, Mode::Browse),
        (View::List, Mode::Preview),
    ] {
        let (mut app, i) = big(40_000, 100);
        place(&mut app, (i.big.1, i.name), 10.0);
        place(&mut app, (i.small.1, i.owner), 130.0);
        // (A list of 40 000 values built for each row would take hours.)
        if view == View::Form {
            let o = place(&mut app, (i.big.1, i.name), 250.0);
            (o.display, o.value_list) = (1, Some(i.list));
        }
        app.mode = Some(mode);
        let mut h = shown_as(app, view);
        time(&format!("{view:?} {mode:?}, first frames"), 1, || {
            h.run_steps(3)
        });
        time(&format!("{view:?} {mode:?}, a frame"), 5, || h.run_steps(5));
    }
    let n = 10_000;
    let (mut app, i) = big(n, 0);
    let d = app.doc.as_mut().unwrap();
    for r in 0..n {
        let tb = d.db.tables.iter_mut().find(|x| x.id == i.small.0).unwrap();
        let x = tb.new_record();
        tb.records[x].values = [(i.owner, format!("r{r}"))].into();
    }
    let db = &mut d.db;
    let owner = engine::related_key(i.small.1, i.owner);
    let req = engine::Request {
        criteria: vec![(owner, "r77".into())],
        omit: false,
    };
    let found = time("find on a related field, 10 000 x 10 000", 1, || {
        engine::find(db, i.big.0, &[req]).unwrap()
    });
    assert_eq!(found.len(), 111);
    let mut all: Vec<usize> = (0..n).collect();
    time("sort on a related field, 10 000 x 10 000", 1, || {
        engine::sort_from(
            db,
            i.big.1,
            &mut all,
            &[(owner, engine::fmfind::sort::Order::Ascending)],
            false,
        )
    });
    let all: Vec<usize> = (0..n).collect();
    let opts = engine::export::Options {
        format: engine::export::Format::Csv,
        fields: vec!["Name".into(), "Sum".into()],
        ..Default::default()
    };
    time("export 10 000 records with a summary", 1, || {
        engine::export::export(db, i.big.1, &all, None, "", &opts).unwrap()
    });
    let rows = (0..n).map(|r| vec![format!("r{r}"), "2".into()]).collect();
    let opts = engine::import::Options {
        mapping: engine::import::Mapping::ByOrder(vec!["Name".into(), "Amount".into()]),
        mode: engine::import::Mode::Update {
            match_fields: vec!["Name".into()],
            add_remaining: true,
        },
        ..Default::default()
    };
    let rep = time("import 10 000 rows, updating 10 000 records", 1, || {
        engine::import::import(db, i.big.0, &all, rows, &opts).unwrap()
    });
    assert_eq!(rep.updated.len(), n);
    let ids: Vec<u32> = db
        .table(i.big.0)
        .unwrap()
        .records
        .iter()
        .map(|r| r.id)
        .collect();
    app.current.insert(app.on(i.big.0), 0);
    assert_eq!(app.table(), Some(i.big.0));
    time("delete 5000 of 10 000 records", 1, || {
        app.delete_records(&(0..5000).collect::<Vec<_>>())
    });
    let d = app.doc.as_ref().unwrap();
    assert_eq!(d.db.table(i.big.0).unwrap().records.len(), ids.len() - 5000);
}

#[allow(clippy::print_stdout)]
fn time<T>(what: &str, times: u32, run: impl FnOnce() -> T) -> T {
    let t = std::time::Instant::now();
    let out = run();
    let ms = t.elapsed().as_secs_f64() * 1000.0 / f64::from(times);
    println!("{what}: {ms:.2} ms");
    out
}
fn frames(what: &str, h: &mut Harness<'_, App>) {
    time(&format!("{what}, first 3 frames"), 1, || h.run_steps(3));
    time(&format!("{what}, a still frame"), 5, || h.run_steps(5));
}
const N: usize = 60_000;
/// Preview of the body and a sub-summary part under each group, both with
/// the text `T <<Sum>>`.
fn sub_summary(app: &mut App, i: &Ids, group: u32) {
    let l = &mut app.doc.as_mut().unwrap().layouts[app.layout];
    l.parts.push(Part {
        kind: part::TRAILING_SUB_SUMMARY,
        top: 24.0,
        height: 24.0,
        break_field: Some((i.big.1, group)),
        ..Default::default()
    });
    for top in [2.0, 26.0] {
        let o = place(app, (i.big.1, i.total), 10.0);
        (o.kind, o.field) = (fmp12::layouts::kind::TEXT, None);
        o.text = Some("T <<Sum>>".into());
        (o.bounds.top, o.bounds.bottom) = (top, top + 20.0);
    }
    app.mode = Some(Mode::Preview);
}

/// `n` records in groups of 120, sorted by group; `Part` is the
/// group's total.
fn grouped(n: usize, m: usize) -> (App, Ids, u32, u32) {
    let (mut app, i) = big(n, m);
    let d = app.doc.as_mut().unwrap();
    let group = FieldSpec::new("Group", DataType::Text);
    let group = d.db.add_field(&mut d.file, i.big.0, &group).unwrap();
    let mut part = FieldSpec::calculated("Part", DataType::Number, "GetSummary ( Sum ; Group )");
    if let fmp12::schema_edit::FieldType::Calculated { stored, .. } = &mut part.field_type {
        *stored = false;
    }
    let part = d.db.add_field(&mut d.file, i.big.0, &part).unwrap();
    let t = d.db.tables.iter_mut().find(|x| x.id == i.big.0).unwrap();
    for (k, r) in t.records.iter_mut().enumerate() {
        r.values.insert(group, format!("g{:03}", k / 120));
    }
    app.last_sort
        .insert(app.on(i.big.0), vec![(group, Order::Ascending).into()]);
    app.sorted.insert(app.on(i.big.0), true);
    (app, i, group, part)
}

/// The slow cases on a table of 60 000 records, to compare two versions:
/// `cargo test -p basecraft --release big_timings -- --ignored --nocapture`
#[test]
#[ignore = "timing; run with --release --ignored --nocapture"]
#[allow(clippy::print_stdout)]
fn big_timings() {
    // The file.
    let (app, i, group, _) = grouped(N, 0);
    let d = app.doc.as_ref().unwrap();
    let bytes = time("save 60 000 new records", 1, || d.db.save(&d.file).unwrap());
    let mut again = App::default();
    time("open the file", 1, || again.open("Big".into(), bytes));
    let db = &d.db;
    let find = |f: u32, c: &str| {
        let criteria = vec![(f, c.to_string())];
        let omit = false;
        engine::find_from(db, i.big.1, &[engine::Request { criteria, omit }]).unwrap()
    };
    time("find a text", 1, || find(i.name, "r777"));
    time("find a number", 1, || find(i.amount, "1"));
    for (what, f) in [("text", i.name), ("number", i.amount)] {
        let mut all: Vec<usize> = (0..N).rev().collect();
        time(&format!("sort by a {what}"), 1, || {
            engine::sort(db, i.big.0, &mut all, &[(f, Order::Ascending)])
        });
    }
    let all: Vec<usize> = (0..N).collect();
    let scope = engine::Scope {
        found: Some(engine::FoundSet {
            table: i.big.0,
            records: &all,
            sort: &[(group, Order::Ascending).into()],
        }),
        self_value: None,
    };
    time("GetSummary ( Sum ; Group ), each of 40 records", 40, || {
        for r in 0..40 {
            let src = "GetSummary ( Sum ; Group )";
            let v = db.eval_source_in(src, i.big.0, i.big.1, Some(r * 1000), &scope);
            assert_eq!(v.unwrap().to_text(), "120");
        }
    });

    // The windows.
    for (view, what) in [(View::List, "List"), (View::Table, "Table")] {
        let (mut app, i, group, _) = grouped(N, 0);
        for (k, f) in [i.name, i.amount, group].into_iter().enumerate() {
            place(&mut app, (i.big.1, f), 10.0 + 110.0 * k as f64);
        }
        let mut h = shown_as(app, view);
        frames(what, &mut h);
        h.event(egui::Event::PointerMoved(egui::pos2(300.0, 400.0)));
        time(&format!("{what}, a frame while scrolling"), 20, || {
            for _ in 0..20 {
                h.event(egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: egui::vec2(0.0, -400.0),
                    phase: egui::TouchPhase::Move,
                    source: egui::MouseWheelSource::Wheel,
                    modifiers: Default::default(),
                });
                h.run_steps(1);
            }
        });
        let at = drawn(&h)
            .into_iter()
            .find(|t| t.0.starts_with('r'))
            .unwrap();
        crate::journey_tests::press(&mut h, at.1 + egui::vec2(3.0, 5.0));
        time(&format!("{what}, a character typed"), 5, || {
            for c in ["a", "b", "c", "d", "e"] {
                h.event(egui::Event::Text(c.into()));
                h.run_steps(1);
            }
        });
    }
    for view in [View::List, View::Table] {
        let (mut app, i, _, part) = grouped(N, 0);
        place(&mut app, (i.big.1, part), 10.0);
        let mut h = shown_as(app, view);
        frames(&format!("GetSummary field, {view:?}"), &mut h);
    }
    let (mut app, i, ..) = grouped(N, 0);
    let o = place(&mut app, (i.big.1, i.total), 10.0);
    (o.kind, o.field) = (fmp12::layouts::kind::TEXT, None);
    o.text = Some("<<Sum>>".into());
    let mut h = shown_as(app, View::List);
    frames("merge field on a summary, List", &mut h);
    let (mut app, i, ..) = grouped(N, 0);
    let names = fmp12::calc::FileNames::load(&app.doc.as_ref().unwrap().file).unwrap();
    let calc = |s: &str| Some(fmp12::calc::compile(s, i.big.1, &names).unwrap().tokens);
    let o = place(&mut app, (i.big.1, i.name), 10.0);
    o.conditions = vec![condition(calc("Sum > 5"))];
    let mut h = shown_as(app, View::List);
    frames("conditional format on a summary, List", &mut h);
}

/// The rest of [`big_timings`]: a drop-down list, a portal, lookups.
#[test]
#[ignore = "timing; run with --release --ignored --nocapture"]
#[allow(clippy::print_stdout)]
fn big_timings_of_related_data() {
    use fmp12::schema::{Lookup, NoMatch};
    // A drop-down list of 60 000 values.
    let (mut app, i, ..) = grouped(N, 0);
    let o = place(&mut app, (i.big.1, i.name), 10.0);
    (o.display, o.value_list) = (1, Some(i.list));
    place(&mut app, (i.big.1, i.amount), 130.0);
    let mut h = harness_for(app);
    frames("drop-down list, closed", &mut h);
    let combo = |h: &Harness<'_, App>| {
        let all = h.query_all_by_role(Role::TextInput).map(|n| n.rect());
        (all.filter(|r| r.left() < 100.0)
            .max_by(|a, b| a.top().total_cmp(&b.top())))
        .unwrap()
    };
    let value = combo(&h).center();
    let number = combo(&h).left_center() + egui::vec2(130.0, 0.0);
    crate::journey_tests::press(&mut h, number);
    time("a character typed next to a drop-down list", 5, || {
        for c in ["1", "2", "3", "4", "5"] {
            h.event(egui::Event::Text(c.into()));
            h.run_steps(1);
        }
    });
    time("drop-down list, opening", 1, || {
        crate::journey_tests::press(&mut h, value)
    });
    time("drop-down list, a frame while open", 5, || h.run_steps(5));
    println!("{} texts drawn", drawn(&h).len());

    // A portal of 60 000 rows.
    let (mut app, i, ..) = grouped(N, N);
    place(&mut app, (i.big.1, i.amount), 10.0);
    let o = place(&mut app, (i.small.1, i.owner), 130.0);
    (o.kind, o.field) = (fmp12::layouts::kind::PORTAL, None);
    o.portal = Some((0x104000 | u64::from(i.small.1), 5, 1));
    let portal = o.id;
    place(&mut app, (i.small.1, i.owner), 130.0).parent = Some(portal);
    let mut h = harness_for(app);
    frames("portal of 60 000 rows", &mut h);
    let ones = drawn(&h).into_iter().filter(|t| t.0 == "1");
    let at = ones.max_by(|a, b| a.1.y.total_cmp(&b.1.y)).unwrap().1;
    crate::journey_tests::press(&mut h, at + egui::vec2(3.0, 5.0));
    time("a character typed next to the portal", 5, || {
        for c in ["1", "2", "3", "4", "5"] {
            h.event(egui::Event::Text(c.into()));
            h.run_steps(1);
        }
    });

    // Lookups of the next lower and next higher value.
    for no_match in [NoMatch::Lower, NoMatch::Higher] {
        let (mut app, i, ..) = grouped(N, 40);
        let d = app.doc.as_mut().unwrap();
        let what = format!("lookup, {no_match:?}, each of 40 records");
        let mut l = FieldSpec::new("Found", DataType::Text);
        l.auto_enter.lookup = Some(Lookup {
            context: i.small.1,
            from: i.big.1,
            field: i.name,
            no_match,
            copy_empty: false,
        });
        d.db.add_field(&mut d.file, i.small.0, &l).unwrap();
        time(&what, 40, || {
            for r in 0..40 {
                d.db.set_values(i.small.0, r, &[(i.owner, format!("r{r}zz"))]);
            }
        });
    }
}

/// What a user meets on a file of 60 000 records kept on disk: opening,
/// scrolling, finds, sorts, typing, committing (the file is saved in
/// place), exporting; then scripts that write record after record.
/// `cargo test -p basecraft --release everyday_timings -- --ignored --nocapture`
#[test]
#[ignore = "timing; run with --release --ignored --nocapture"]
#[allow(clippy::print_stdout)]
fn everyday_timings() {
    let (mut app, i, group, _) = grouped(N, 500);
    let d = app.doc.as_mut().unwrap();
    let twice = FieldSpec::calculated("Twice", DataType::Number, "Amount * 2");
    d.db.add_field(&mut d.file, i.big.0, &twice).unwrap();
    let when = FieldSpec::new("When", DataType::Date);
    let when = d.db.add_field(&mut d.file, i.big.0, &when).unwrap();
    let city = FieldSpec::new("City", DataType::Text);
    let city = d.db.add_field(&mut d.file, i.small.0, &city).unwrap();
    let groups =
        d.db.add_occurrence(&mut d.file, i.small.0, "Groups")
            .unwrap();
    let rel = RelationshipSpec::equal(i.big.1, group, groups, i.owner);
    d.db.add_relationship(&mut d.file, &rel).unwrap();
    let t = d.db.tables.iter_mut().find(|x| x.id == i.big.0).unwrap();
    for (k, r) in t.records.iter_mut().enumerate() {
        let v = format!("{}/{}/2024", 1 + k % 12, 1 + k % 28);
        r.values.insert(when, v);
        r.values.insert(i.amount, format!("{}", k * 7 % 1000));
    }
    let t = d.db.tables.iter_mut().find(|x| x.id == i.small.0).unwrap();
    for (k, r) in t.records.iter_mut().enumerate() {
        let v = [
            (i.owner, format!("g{k:03}")),
            (city, format!("c{}", k * 7 % 97)),
        ];
        r.values = v.into();
    }
    let dir = std::env::temp_dir().join("basecraft_everyday");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("Big.fmp12");
    std::fs::write(&path, d.db.save(&d.file).unwrap()).unwrap();
    println!("file: {} MB", std::fs::metadata(&path).unwrap().len() >> 20);

    let open = |view: View| {
        let mut app = App::default();
        app.load_path(&path);
        let d = app.doc.as_ref().unwrap();
        app.layout = d.layouts.iter().position(|l| l.name == "Test").unwrap();
        for (k, f) in [i.name, i.amount, group, when].into_iter().enumerate() {
            place(&mut app, (i.big.1, f), 10.0 + 110.0 * k as f64);
        }
        place(&mut app, (groups, city), 460.0);
        let l = &mut app.doc.as_mut().unwrap().layouts[app.layout];
        let views = fmstore::layouts::Views {
            allowed: [true; 3],
            default: view as u8,
        };
        l.options = views.encode(l.options);
        app.mode = Some(Mode::Browse);
        let mut h = harness_for(app);
        h.run_steps(1);
        h
    };
    drop(time("open the file, first frame", 1, || open(View::Form)));
    for view in [View::Form, View::List, View::Table] {
        let mut h = open(view);
        frames(&format!("{view:?}"), &mut h);
        assert_eq!(h.state().view, view);
        if view != View::Form {
            h.event(egui::Event::PointerMoved(egui::pos2(300.0, 400.0)));
            let steps = 20;
            time(&format!("{view:?}, a frame while scrolling"), steps, || {
                for _ in 0..steps {
                    h.event(egui::Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Point,
                        delta: egui::vec2(0.0, -400.0),
                        phase: egui::TouchPhase::Move,
                        source: egui::MouseWheelSource::Wheel,
                        modifiers: Default::default(),
                    });
                    h.run_steps(1);
                }
            });
        }
        let mut at = drawn(&h);
        at.retain(|t| t.0.starts_with('r') && t.0.ends_with(|c: char| c.is_ascii_digit()));
        let at = at[at.len() / 2].1;
        crate::journey_tests::press(&mut h, at + egui::vec2(3.0, 5.0));
        time(&format!("{view:?}, a character typed"), 5, || {
            for c in ["a", "b", "c", "d", "e"] {
                h.event(egui::Event::Text(c.into()));
                h.run_steps(1);
            }
        });
        assert!(h.state().dirty, "typed nothing");
        time(&format!("{view:?}, commit"), 1, || {
            assert!(h.state_mut().commit_record())
        });
        time(
            &format!("{view:?}, frame after it (saves in place)"),
            1,
            || h.run_steps(1),
        );
        assert!(!h.state().dirty, "{:?}", h.state().error);
        h.state_mut().new_record();
        h.run_steps(1);
        time(&format!("{view:?}, commit a new record, saved"), 1, || {
            assert!(h.state_mut().commit_record());
            h.run_steps(1);
        });
        time(&format!("{view:?}, delete a record, saved"), 1, || {
            h.state_mut().delete_records(&[N]);
            h.run_steps(1);
        });
        assert!(!h.state().dirty, "{:?}", h.state().error);
    }

    let mut app = App::default();
    app.load_path(&path);
    let d = app.doc.as_mut().unwrap();
    let db = &d.db;
    let find = |f: u32, c: &str| {
        let criteria = vec![(f, c.to_string())];
        let omit = false;
        engine::find_from(db, i.big.1, &[engine::Request { criteria, omit }]).unwrap()
    };
    time("find a text", 1, || find(i.name, "r777"));
    time("find a number", 1, || find(i.amount, "7"));
    time("find a range of numbers", 1, || find(i.amount, "10...20"));
    time("find a date", 1, || find(when, "1/1/2024"));
    let related = engine::related_key(groups, city);
    time("find in a related field", 1, || find(related, "c7"));
    use engine::fmfind::sort::Order as By;
    for (what, f) in [
        ("text", i.name),
        ("number", i.amount),
        ("date", when),
        ("related field", related),
    ] {
        let mut all: Vec<usize> = (0..N).collect();
        time(&format!("sort by a {what}"), 1, || {
            engine::sort_from(db, i.big.1, &mut all, &[(f, By::Ascending)], false)
        });
    }
    let all: Vec<usize> = (0..N).collect();
    for format in [engine::export::Format::Csv, engine::export::Format::Xlsx] {
        let fields = ["Name", "Amount", "Group", "When", "Twice", "Groups::City"];
        let opts = engine::export::Options {
            format,
            fields: fields.map(String::from).to_vec(),
            ..Default::default()
        };
        time(&format!("export, {format:?}"), 1, || {
            engine::export::export(db, i.big.1, &all, None, "", &opts).unwrap()
        });
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

/// What a file defines is read from its own pages, not through the pages
/// of 60 000 records (the formatting bar asks for the fonts each frame).
#[test]
fn a_files_definitions_are_read_without_its_records() {
    let (mut app, i, ..) = grouped(3000, 0);
    let d = app.doc.as_mut().unwrap();
    let good = d.db.save(&d.file).unwrap();
    let file = fmp12::File::from_bytes(good.clone()).unwrap();
    // A page in the middle of the records, no longer readable.
    let of_records = file.leaves_where(|a, b| a == i.big.0 && b == Some(5));
    let of_records = of_records.unwrap();
    let page = of_records[of_records.len() / 2] as usize * fmp12::SECTOR;
    let mut bad = good.clone();
    bad[page + 20..page + fmp12::SECTOR].fill(0xFF);
    assert!(fmstore::tree::scan_items(&bad).is_err());
    macro_rules! same {
        ($($read:path),*) => {$(
            assert_eq!($read(&bad).unwrap(), $read(&good).unwrap());
        )*};
    }
    use fmstore::{layouts, menus, occurrences, scripts, themes};
    same!(
        themes::read_fonts,
        themes::read_theme_catalogue,
        layouts::read_themes,
        layouts::read_layouts,
        layouts::read_layout_header,
        layouts::read_layout_list,
        layouts::read_layout_tree,
        scripts::read_scripts,
        scripts::read_script_header,
        scripts::read_script_tree,
        menus::read_menus,
        menus::read_menu_sets,
        menus::read_default_set,
        occurrences::read_occurrences,
        occurrences::read_sources,
        occurrences::read_source_catalog,
        fmstore::relations::read_relationships,
        fmstore::customfunctions::read_custom_functions,
        fmstore::customfunctions::read_custom_function_header,
        fmstore::valuelists::read_value_list_header,
        fmstore::savedfinds::read_finds,
        fmstore::icons::read_icons
    );
}

/// A script's work on one record after the other, each written:
/// `cargo test -p basecraft --release written_timings -- --ignored --nocapture`
#[test]
#[ignore = "timing; run with --release --ignored --nocapture"]
#[allow(clippy::print_stdout)]
fn written_timings() {
    use fmp12::graph::{JoinOp, Predicate};
    use fmp12::schema::{Lookup, NoMatch};
    let each = 40;
    for (what, by_group) in [("one criterion", false), ("two criteria", true)] {
        let (mut app, i, group, _) = grouped(N, 0);
        let d = app.doc.as_mut().unwrap();
        let other = d.db.add_occurrence(&mut d.file, i.big.0, "Same").unwrap();
        let mut rel = RelationshipSpec::equal(i.big.1, i.name, other, i.name);
        if by_group {
            let first = Predicate {
                op: JoinOp::Equal,
                left_field: group,
                right_field: group,
            };
            rel.predicates.insert(0, first);
        }
        d.db.add_relationship(&mut d.file, &rel).unwrap();
        let mut l = FieldSpec::new("Found", DataType::Text);
        l.auto_enter.lookup = Some(Lookup {
            context: i.big.1,
            from: other,
            field: i.amount,
            no_match: NoMatch::Lower,
            copy_empty: false,
        });
        d.db.add_field(&mut d.file, i.big.0, &l).unwrap();
        time(
            &format!("lookup lower in its own table, {what}"),
            each,
            || {
                for r in 0..each as usize {
                    let v = format!("r{}zz", r * 1001);
                    d.db.set_values(i.big.0, r * 1000, &[(i.name, v)]);
                }
            },
        );
    }
    // GetSummary between two writes of the table summarised.
    let (mut app, i, group, _) = grouped(N, 0);
    let d = app.doc.as_mut().unwrap();
    let mut cost = FieldSpec::calculated("Cost", DataType::Number, "Amount + 1");
    if let fmp12::schema_edit::FieldType::Calculated { stored, .. } = &mut cost.field_type {
        *stored = false;
    }
    let cost = d.db.add_field(&mut d.file, i.big.0, &cost).unwrap();
    let costs = FieldSpec::summary("Costs", SummaryOp::Total, cost);
    d.db.add_field(&mut d.file, i.big.0, &costs).unwrap();
    let all: Vec<usize> = (0..N).collect();
    for (what, src, write) in [
        (
            "GetSummary by group, written",
            "GetSummary ( Sum ; Group )",
            true,
        ),
        ("the found set's total, written", "Sum", true),
        (
            "GetSummary of an unstored calculation",
            "GetSummary ( Costs ; Group )",
            false,
        ),
        ("the total of an unstored calculation", "Costs", false),
    ] {
        time(what, each, || {
            for r in 0..each as usize {
                let scope = engine::Scope {
                    found: Some(engine::FoundSet {
                        table: i.big.0,
                        records: &all,
                        sort: &[(group, Order::Ascending).into()],
                    }),
                    self_value: None,
                };
                let v =
                    d.db.eval_source_in(src, i.big.0, i.big.1, Some(r * 1000), &scope);
                let v = v.unwrap().to_text();
                if write {
                    d.db.set_values(i.big.0, r * 1000, &[(i.amount, v)]);
                }
            }
        });
    }
    // Preview of a sub-summary part with a merge field on a summary.
    let (mut app, i, group, _) = grouped(N, 0);
    sub_summary(&mut app, &i, group);
    let mut h = shown_as(app, View::List);
    frames("Preview, merged summary by group", &mut h);
    time("Preview, turning to the last page", 1, || {
        h.state_mut().page = usize::MAX;
        h.run_steps(1);
    });
    // The same through a script: Set Field, Commit Records, next record.
    let (mut app, i, ..) = grouped(N, 0);
    let d = app.doc.as_ref().unwrap();
    let names = script::text::Names {
        db: &d.db,
        scripts: &[],
    };
    use fmp12::scripts::{FieldRef, RecordDest, Step, StepParams, id};
    let mut steps = Vec::new();
    for _ in 0..each {
        let mut set = Step::new(id::SET_FIELD);
        set.params = StepParams::SetField {
            field: Some(FieldRef {
                to: i.big.1,
                field: i.amount,
                repetition: 1,
            }),
            value: Some(
                names
                    .compile("GetSummary ( Big::Sum ; Big::Group )")
                    .unwrap(),
            ),
            repetition: None,
        };
        let mut go = Step::new(id::GO_TO_RECORD);
        go.params = StepParams::GoToRecord {
            dest: RecordDest::Next,
            exit_after_last: false,
            dialog: false,
        };
        steps.extend([set, Step::new(id::COMMIT), go]);
    }
    app.engine
        .as_mut()
        .unwrap()
        .scripts
        .push(fmp12::scripts::Script {
            id: 901,
            name: "Totals".into(),
            options: 0,
            steps,
        });
    let mut h = shown_as(app, View::Form);
    h.run_steps(3);
    h.state_mut().pending_script = Some(901);
    time("script: Set Field [GetSummary], commit, next", each, || {
        h.run_steps(1);
        while h.state().active.is_some() {
            h.run_steps(1);
        }
    });
}

/// A formula condition that paints the text bold.
fn condition(calc: Option<Vec<u8>>) -> fmp12::layouts::Condition {
    use fmp12::theme::{NORMAL, SELF, Value, prop, with_local_prop};
    let style = with_local_prop(&[], SELF, NORMAL, prop::FONT_WEIGHT, Some(&Value::Enum(2)));
    let k = fmp12::layouts::Condition {
        op: fmp12::layouts::op::FORMULA,
        calc,
        ..Default::default()
    };
    fmp12::layouts::Condition {
        format: k.with_style(&style, 1),
        ..k
    }
}
