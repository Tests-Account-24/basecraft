//! SCH-08 v1.8 §2.13: the action step of a custom menu's item, M40–M43 as
//! bytes, on a file built here.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use fmp12::scripts::{Calc, FieldRef, Step, StepParams, id, menu_action};
use fmp12::scripts_save::menu_action_items;
use fmstore::menus::{
    self as mn, Item, NewItem, NewMenu, OPTIONS_OBSERVED, order_menu_items, read_menus,
    set_item_action, set_item_overrides, update_menu_item,
};
use fmstore::tree::{ItemKey, scan_items};
use fmstore::update::Layout;

type Store = BTreeMap<ItemKey, Vec<u8>>;

const WHO: fmstore::tables::Author<'static> = fmp12::save::AUTHOR;

fn store(f: &[u8]) -> Store {
    scan_items(f).unwrap().into_iter().collect()
}

/// A value of menu 25's node.
fn value(f: &[u8], path: &[&[u8]]) -> Option<Vec<u8>> {
    let base: [&[u8]; 3] = [&[0x41], &[5], &[25]];
    let full = base.iter().chain(path).map(|k| k.to_vec()).collect();
    store(f).remove(&ItemKey::value(full))
}

fn text(t: &str) -> fmstore::scripts::Calc {
    let c = fmstore::containers::text_constant(t).unwrap();
    fmstore::scripts::Calc {
        source: c.clone(),
        exec: c,
    }
}

fn items(f: &[u8]) -> Vec<Item> {
    read_menus(f).unwrap().remove(&25).unwrap().items
}

/// Menu `MA` (25): « A », « B », « C ».
fn ma() -> Vec<u8> {
    let mut f = fmp12::schema_edit::new_file("cm").unwrap();
    let menu = NewMenu {
        name: "MA",
        comment: "",
        title: None,
        options: OPTIONS_OBSERVED,
    };
    let at = Layout::default();
    assert_eq!(mn::create_menu(&mut f, &menu, WHO, at).unwrap(), 25);
    for n in ["A", "B", "C"] {
        let item = NewItem::Command {
            command: 0,
            name: Some(text(n)),
        };
        mn::add_menu_item(&mut f, 25, &item, None, WHO, at).unwrap();
    }
    f
}

fn act(f: &mut Vec<u8>, pos: usize, s: &Step) {
    let (r, p) = menu_action_items(s).unwrap();
    set_item_action(f, 25, pos, &r, &p, WHO, Layout::default()).unwrap();
}

fn set_x() -> Step {
    let constant = |t| Some(Calc(fmstore::containers::text_constant(t).unwrap()));
    let mut s = Step::new(id::SET_VARIABLE);
    s.params = StepParams::SetVariable {
        name: "$x".into(),
        value: constant("Bonjour"),
        repetition: constant("1"),
    };
    s
}

/// M40's file: B = *Définir variable*, C = *Nouvel enregistrement*.
fn m40() -> Vec<u8> {
    let mut f = ma();
    act(&mut f, 1, &set_x());
    act(&mut f, 2, &Step::new(id::NEW_RECORD));
    f
}

#[test]
fn m40_m41_the_step_in_the_record_and_its_options() {
    let mut f = m40();
    let it = items(&f);
    let got: Vec<(u8, String)> = it
        .iter()
        .map(|i| {
            let hex = i.bytes[12..26].iter().map(|b| format!("{b:02X}"));
            (i.bytes[3], hex.collect())
        })
        .collect();
    assert_eq!(
        got,
        [
            (0x41, "0001000000000040020101020100".into()),
            (0x49, "008D000000004004020102000000".into()),
            (0x49, "0007000000000000020103000000".into()),
        ],
        "M40"
    );
    assert!(it.iter().all(|i| i.bytes[26..] == [0; 11]));
    // M41.
    assert_eq!(
        value(&f, &[&[5], &[2], &[0, 0], &[1]]),
        Some(vec![0x7E, 0x22])
    );
    let calc = |k: &[u8]| value(&f, &[&[5], &[2], k, &[5], &[5]]);
    assert_eq!(calc(&[0, 1]), fmstore::containers::text_constant("Bonjour"));
    assert_eq!(calc(&[0, 2]), fmstore::containers::text_constant("1"));
    assert!(it[2].params.is_empty(), "a step without options adds none");
    assert_eq!(value(&f, &[&[5], &[0]]), Some(vec![1, 3]));

    // Read back as a script's step.
    let steps: Vec<Step> = it.iter().map(|i| menu_action(i).unwrap()).collect();
    assert_eq!(steps[1].params, set_x().params);
    assert_eq!(steps[2].id, id::NEW_RECORD);
    assert!(matches!(
        steps[0].params,
        StepParams::PerformScript { script: None, .. }
    ));
    // Written again, nothing but the change counter moves.
    act(&mut f, 1, &steps[1]);
    assert_eq!(items(&f), it);
    // Another step: the options of the first go, the name stays.
    act(&mut f, 1, &Step::new(id::NEW_RECORD));
    let b = &items(&f)[1];
    assert!(b.params.is_empty() && b.name == it[1].name && b.install == it[1].install);
}

/// Perform Script's script is at bytes 23–25, longer from 128 on.
#[test]
fn perform_script_reference() {
    for n in [7, 300] {
        let mut f = ma();
        let mut s = Step::new(id::PERFORM_SCRIPT);
        s.params = StepParams::PerformScript {
            script: Some(n),
            parameter: Some(Calc(fmstore::containers::text_constant("p").unwrap())),
        };
        act(&mut f, 0, &s);
        let it = &items(&f)[0];
        if n == 7 {
            assert_eq!(it.bytes[23..26], [2, 1, 7]);
        } else {
            assert_eq!(it.bytes[23..25], [3, 2]);
        }
        assert_eq!(menu_action(it).unwrap().params, s.params);
        // Now a sub-menu, whose menu takes the reference's place.
        let sub = NewItem::Submenu(25);
        update_menu_item(&mut f, 25, 0, &sub, None, WHO, Layout::default()).unwrap();
        let it = &items(&f)[0];
        assert_eq!(it.submenu(), Some(25));
        assert_eq!(
            it.bytes[12..26],
            [0, 1, 0, 0, 0, 0, 0, 0x40, 2, 1, 1, 2, 1, 25]
        );
        assert!(it.params.is_empty());
    }
}

/// M42 / M43: only the table moves, records and sub-nodes stay.
#[test]
fn m42_a_move_reorders_the_table_only() {
    let mut f = m40();
    let (was, it) = (store(&f), items(&f));
    order_menu_items(&mut f, 25, &[0, 1, 2], WHO, Layout::default()).unwrap();
    assert_eq!(store(&f), was, "no move: nothing");
    order_menu_items(&mut f, 25, &[0, 2, 1], WHO, Layout::default()).unwrap();
    let now = store(&f);
    let changed: Vec<Vec<Vec<u8>>> = was
        .keys()
        .chain(now.keys())
        .filter(|k| was.get(k) != now.get(k))
        .map(|k| k.full.clone())
        .collect();
    let node = [vec![0x41], vec![5], vec![25]];
    let head = [vec![0x41], vec![1]];
    assert!(
        changed.iter().any(|k| k.starts_with(&head)),
        "41/01 counter"
    );
    for k in &changed {
        let ok = k.starts_with(&head) && k[2][0] == 0xFC
            || k.starts_with(&node) && (k[3] == [7] || k[3][0] == 0xFC);
        assert!(ok, "{k:x?}");
    }
    let after = items(&f);
    assert_eq!(after, [it[0].clone(), it[2].clone(), it[1].clone()]);
    assert_eq!(after[1].bytes[20..23], [2, 1, 3]);
    assert_eq!(value(&f, &[&[5], &[0]]), Some(vec![1, 3]));
}

/// The number of a deleted item is not given again: `05` key `00` is the
/// highest number, not the count.
#[test]
fn deleted_numbers_are_not_reused() {
    let mut f = m40();
    let at = Layout::default();
    mn::remove_menu_item(&mut f, 25, 2, WHO, at).unwrap();
    assert_eq!(value(&f, &[&[5], &[0]]), Some(vec![1, 3]));
    let item = NewItem::Separator;
    mn::add_menu_item(&mut f, 25, &item, None, WHO, at).unwrap();
    assert_eq!(items(&f)[2].bytes[20..23], [2, 1, 4]);
    assert_eq!(value(&f, &[&[5], &[0]]), Some(vec![1, 4]));
}

/// A step that names a field cannot be kept yet; what is stored and not
/// understood is not given to run. Byte 15 = `04`, as BaseCraft 0.1.2 wrote
/// an action, reads as *Exécuter script* with no script.
#[test]
fn refused_and_old() {
    let mut s = Step::new(id::SET_FIELD);
    s.params = StepParams::SetField {
        field: Some(FieldRef {
            to: 1,
            field: 1,
            repetition: 1,
        }),
        value: None,
        repetition: None,
    };
    assert!(menu_action_items(&s).is_none());
    let it = items(&m40());
    let mut odd = it[2].clone();
    odd.bytes[30] = 1;
    assert!(menu_action(&odd).is_none(), "a reference of unknown place");
    let mut odd = it[2].clone();
    odd.bytes[12..14].copy_from_slice(&[0x7F, 0]);
    assert!(menu_action(&odd).is_none(), "an unknown step");
    let mut odd = it[1].clone();
    odd.params.push((ItemKey::value(vec![vec![0x44]]), vec![1]));
    assert!(menu_action(&odd).is_none(), "an unknown key");
    let mut old = it[0].clone();
    old.bytes[3] |= 8;
    old.bytes[15] = 4;
    old.bytes[23..26].fill(0);
    let s = menu_action(&old).unwrap();
    assert!(matches!(
        s.params,
        StepParams::PerformScript { script: None, .. }
    ));

    // The box alone keeps the step, ticked or not.
    let mut f = m40();
    set_item_overrides(&mut f, 25, 1, None, false, WHO, Layout::default()).unwrap();
    let b = &items(&f)[1];
    assert!(!b.action());
    assert_eq!(
        (&b.bytes[12..], &b.params),
        (&it[1].bytes[12..], &it[1].params)
    );
}

/// Go to Layout by calculation names no layout in its record (an empty
/// reference): a menu item keeps it, also after a layout was chosen.
#[test]
fn go_to_layout_by_name() {
    use fmp12::scripts::LayoutDest;
    let name = Calc(fmstore::containers::text_constant("Bonjour").unwrap());
    let to = |dest| StepParams::GoToLayout { dest, animation: 0 };
    let mut s = Step::new(id::GO_TO_LAYOUT);
    s.params = to(LayoutDest::Layout(300));
    s.sync();
    assert!(menu_action_items(&s).is_none());
    let by_name = to(LayoutDest::NameByCalc(name));
    s.params = by_name.clone();
    let mut f = ma();
    act(&mut f, 0, &s);
    assert_eq!(menu_action(&items(&f)[0]).unwrap().params, by_name);
}
