//! What is typed, designed or open is not lost: rows and fields hidden by
//! what is typed in them, layouts with unsaved changes, New File.

use super::*;
use crate::design::{Designer, Tab};
use crate::trigger_tests::script;

fn compiled(app: &App, s: &str) -> Vec<u8> {
    crate::design::objects::compile(app.doc.as_ref().unwrap(), s).unwrap()
}

fn object(app: &mut App, id: u64) -> &mut LayoutObject {
    let i = app.layout;
    let l = &mut app.doc.as_mut().unwrap().layouts[i];
    l.objects.iter_mut().find(|o| o.id == id).unwrap()
}

/// The records the portal shows.
fn rows(h: &Harness<'_, App>) -> Vec<usize> {
    let d = h.state().doc.as_ref().unwrap();
    let p = layout(h).objects.iter().find(|o| o.id == 110).unwrap();
    let to = |n: &str| d.db.occurrences.iter().find(|o| o.name == n).unwrap().id;
    portal_rows(d, p, to("Bills"), 0, to("Lines"), &[])
}

/// REL-D2 R13, R14 (T15, T59): the line being made stays shown, last,
/// whatever the portal's filter and sort say, until it is committed.
#[test]
fn a_line_being_made_stays_shown() {
    use fmp12::{graph::SortKey, scripts::SortOrder};
    let made = |sorted: bool| {
        let mut app = bills(1, 2, 4);
        let filter = compiled(&app, "Lines::Qty > 0");
        let item = object(&mut app, 111).field.unwrap();
        let p = object(&mut app, 110);
        if sorted {
            p.portal_flags |= portal_flags::SORT;
            let (to, f) = (item.0 as u32 & 0xFFF, item.1 as u32);
            p.portal_sort = vec![SortKey::new(to, f, SortOrder::Ascending)];
        } else {
            p.portal_flags |= portal_flags::FILTER;
            p.portal_filter = Some(filter);
        }
        let mut h = run(app);
        enter(&mut h, 111, 2);
        typed(&mut h, "A");
        typed(&mut h, "B");
        assert_eq!(values(&h, "Lines", "Item"), ["L1", "L2", "AB"]);
        assert_eq!(editor(&h).as_deref(), Some("AB"));
        // Its other field, in the same row.
        key(&mut h, Key::Tab);
        assert_eq!(rows(&h), [0, 1, 2]);
        assert!(painted(&h, "AB") > 0);
        h
    };
    // The filter leaves it out once committed.
    let mut h = made(false);
    assert!(h.state_mut().commit_record());
    h.run_steps(3);
    assert!(h.state().editing.is_none());
    assert_eq!(rows(&h), [0, 1]);
    assert_eq!(painted(&h, "AB"), 0);
    // The sort places it.
    let mut h = made(true);
    assert!(h.state_mut().commit_record());
    h.run_steps(3);
    assert_eq!(rows(&h), [2, 0, 1]);
}

/// The filter is still for the other lines while one is made.
#[test]
fn a_line_changed_follows_the_filter() {
    let mut app = bills(1, 3, 4);
    let filter = compiled(&app, "Lines::Qty > 1");
    let p = object(&mut app, 110);
    p.portal_flags |= portal_flags::FILTER;
    p.portal_filter = Some(filter);
    let mut h = run(app);
    assert_eq!(rows(&h), [1, 2]);
    enter(&mut h, 111, 2);
    typed(&mut h, "N");
    assert_eq!(rows(&h), [1, 2, 3]);
}

/// LAY-D7 R19: a field hidden by what is typed in it stays until it is
/// left.
#[test]
fn a_field_hidden_by_its_typing_stays_until_left() {
    let mut app = no_portal(bills(1, 0, 1));
    let hide = compiled(&app, "Bills::Nom = \"Bx\"");
    object(&mut app, 100).hide = Some(hide);
    let mut h = run(app);
    enter(&mut h, 100, 0);
    retype(&mut h, "Bx");
    assert_eq!(editor(&h).as_deref(), Some("Bx"));
    typed(&mut h, "y");
    assert_eq!(values(&h, "Bills", "Nom"), ["Bxy"]);
    key(&mut h, Key::Backspace);
    assert_eq!(editor(&h).as_deref(), Some("Bx"));
    key(&mut h, Key::Tab);
    assert_eq!(values(&h, "Bills", "Nom"), ["Bx"]);
    assert_eq!(painted(&h, "Bx"), 0, "hidden once left");
    // Tab went on to the next field, not to the first one.
    assert_eq!(editor(&h).as_deref(), Some("V1"));
}

/// The same in a portal: in the row typed in only, and in the creation row
/// from its first character.
#[test]
fn a_portal_field_hidden_by_its_typing_stays_in_its_row() {
    let mut app = bills(1, 2, 4);
    let hide = compiled(&app, "Lines::Item = \"L2\" or Lines::Item = \"N\"");
    object(&mut app, 111).hide = Some(hide);
    let mut h = run(app);
    let inputs = |h: &Harness<'_, App>, s: &str| {
        let all = h.query_all_by_role(Role::TextInput);
        all.filter(|n| n.accesskit_node().value().as_deref() == Some(s))
            .count()
    };
    assert_eq!((inputs(&h, "L1"), inputs(&h, "L2")), (1, 0));
    enter(&mut h, 111, 0);
    retype(&mut h, "L2");
    assert_eq!(editor(&h).as_deref(), Some("L2"));
    assert_eq!(inputs(&h, "L2"), 1, "not in the other row");
    key(&mut h, Key::Tab);
    assert_eq!(painted(&h, "L2"), 0);
    enter(&mut h, 111, 2);
    typed(&mut h, "N");
    typed(&mut h, "w");
    assert_eq!(values(&h, "Lines", "Item"), ["L2", "L2", "Nw"]);
}

/// SCR-D5 R3: a timer due in Layout mode waits, and the unsaved changes of
/// the layout stay unsaved.
#[test]
fn a_timer_waits_for_layout_mode_to_end() {
    let mut app = no_portal(bills(1, 0, 1));
    script(&mut app, 90, "tick", "$$tick + 1", None);
    let mut h = run(app);
    h.state_mut().engine.as_mut().unwrap().timer = Some(script::Timer {
        script: 90,
        parameter: None,
        interval: 0.1,
    });
    let wait = |h: &mut Harness<'_, App>| {
        for _ in 0..8 {
            h.step();
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    };
    let ticks = |h: &Harness<'_, App>| crate::trigger_tests::global(h, "$$tick");
    h.state_mut().enter_layout();
    h.run_steps(2);
    let before = ticks(&h);
    let ds = h.state_mut().designer.as_mut().unwrap();
    ds.layout.objects[0].bounds.left += 7.0;
    wait(&mut h);
    assert_eq!(ticks(&h), before);
    assert_eq!(h.state().mode(), Mode::Layout);
    assert!(h.state().designer.as_ref().unwrap().changed());
    assert_eq!(layout(&h).objects[0].bounds.left, 10.0);
    // Not saved: Browse mode, and the timer again.
    let app = h.state_mut();
    let d = app.doc.as_ref().unwrap();
    app.designer.as_mut().unwrap().start_over(d);
    app.leave_layout(crate::design::Then::Exit);
    h.run_steps(2);
    wait(&mut h);
    assert_ne!(ticks(&h), before);
}

/// The New File step opens the new file beside this one, whose unsaved
/// records stay.
#[test]
fn the_new_file_step_keeps_the_open_file() {
    let mut app = no_portal(bills(2, 0, 1));
    let step = fmp12::scripts::Step::new(82);
    app.engine.as_mut().unwrap().scripts = vec![fmp12::scripts::Script {
        id: 90,
        name: "New".into(),
        steps: vec![step],
        ..Default::default()
    }];
    app.dirty = true;
    let mut h = run(app);
    h.state_mut().pending_script = Some(90);
    h.run_steps(4);
    assert_eq!(values(&h, "Bills", "Nom"), ["B1", "B2"]);
    assert!(h.state().dirty);
    let others = &h.state().others;
    assert_eq!(others.len(), 1);
    assert!(others[0].doc.is_some());
}

/// The inspector's formats for two fields: drawn, they change nothing; a
/// setting changed is given to both, their others stay.
#[test]
fn the_inspector_changes_one_setting_of_several_fields() {
    use fmp12::formats::{Format, NumberStyle};
    let mut app = no_portal(bills(1, 0, 1));
    for (id, decimals, symbol, graphic) in [(100, 20, "€", 0x95), (101, 1, "£", 5)] {
        let mut f = Format::new_default();
        f.fmt.number.style = NumberStyle::Decimal;
        f.fmt.number.decimals = Some(decimals);
        f.fmt.number.symbol = symbol.into();
        f.graphic = Some(graphic);
        object(&mut app, id).format = Some(f);
    }
    let mut h = run(app);
    h.state_mut().enter_layout();
    let ds = h.state_mut().designer.as_mut().unwrap();
    ds.tab = Tab::Data;
    ds.select([100, 101]);
    h.run_steps(4);
    let formats = |h: &Harness<'_, App>| {
        let l = &h.state().designer.as_ref().unwrap().layout;
        [100, 101].map(|id| {
            let o = l.objects.iter().find(|o| o.id == id).unwrap();
            o.format.clone().unwrap()
        })
    };
    assert!(!h.state().designer.as_ref().unwrap().changed());
    let mut want = formats(&h);
    h.get_by_label(tr("Hide zero")).click();
    h.run_steps(3);
    for f in &mut want {
        f.fmt.number.hide_zero = true;
    }
    assert_eq!(formats(&h), want);
}

/// Two windows in Layout mode on one layout: neither saves over the other,
/// and a change refused is said.
#[test]
fn two_windows_change_one_layout_in_turn() {
    fn left<'a>(h: &'a mut Harness<'_, App>) -> &'a mut f64 {
        let ds = h.state_mut().designer.as_mut().unwrap();
        &mut ds.layout.objects[0].bounds.left
    }
    let changed = |h: &Harness<'_, App>| h.state().designer.as_ref().is_some_and(Designer::changed);
    let mut h = run(no_portal(bills(1, 0, 1)));
    h.state_mut().enter_layout();
    h.state_mut().new_window();
    h.run_steps(3);
    let second = h.state().front_name();
    // The second window's change waits, unsaved: the first may not make one.
    *left(&mut h) = 33.0;
    h.run_steps(3);
    h.state_mut().select_window("Bills");
    h.run_steps(3);
    assert!(h.state().messages.is_empty());
    *left(&mut h) = 55.0;
    h.run_steps(3);
    assert_eq!(h.state().messages.len(), 1);
    assert!(sees(&h, "unsaved changes in a different window"));
    assert_eq!(*left(&mut h), 10.0);
    h.state_mut().messages.clear();
    // The second one saves: the first shows it, and may change it now.
    h.state_mut().select_window(&second);
    h.run_steps(3);
    assert!(changed(&h));
    assert_eq!(*left(&mut h), 33.0);
    let app = h.state_mut();
    let d = app.doc.as_mut().unwrap();
    app.designer.as_mut().unwrap().apply(d);
    h.run_steps(3);
    h.state_mut().select_window("Bills");
    h.run_steps(3);
    assert_eq!(*left(&mut h), 33.0);
    *left(&mut h) = 55.0;
    h.run_steps(2);
    assert!(h.state().messages.is_empty() && changed(&h));
}
