//! Behaviours of the script steps and of the window's `Get` functions the
//! specs state and the engine missed (audit of 2026-12-29), each through
//! the engine as a script runs it.

use super::steps::{calc, exit_c, go, rawp, with_fields};
use super::*;
use crate::steps::sid;
use fmp12::layouts::{LayoutObject, kind};

fn decimal_comma(h: &mut TestHost) {
    h.db.locale = fmp12::schema::Locale {
        date_order: fmp12::schema::DateOrder::Dmy,
        decimal: ',',
        language: 24,
        ..Default::default()
    };
}

fn to_field(f: u32, select: bool) -> Step {
    let field = Some(field(f));
    step(id::GO_TO_FIELD, StepParams::GoToField { field, select })
}

fn to_object(h: &TestHost, name: &str, repetition: Option<&str>) -> Step {
    step(
        id::GO_TO_OBJECT,
        StepParams::GoToObject {
            name: Some(calc(h, &format!("\"{name}\""))),
            repetition: repetition.map(|r| calc(h, r)),
        },
    )
}

fn find_mode() -> Step {
    step(
        id::ENTER_FIND_MODE,
        StepParams::Find {
            restore: false,
            requests: vec![],
            pause: false,
        },
    )
}

/// Runs `s` alone; its error.
fn one(e: &mut Engine, h: &mut TestHost, s: Step) -> u32 {
    e.run_step(h, &s).last_error
}

fn get(e: &mut Engine, h: &mut TestHost, src: &str) -> String {
    let c = calc(h, src);
    e.evaluate(h, &c).unwrap().to_text()
}

/// CAL-02 §2.3: a step's calculated number is read in the file's formats
/// (`2,5` with a decimal comma), a text's digits too.
#[test]
fn calculated_numbers_in_a_decimal_comma_file() {
    let mut h = TestHost::new(PEOPLE);
    decimal_comma(&mut h);
    with_fields(&mut h);
    let mut e = Engine::new(vec![]);
    let size = [
        calc(&h, "\"\""),
        calc(&h, "601 / 2"),
        calc(&h, "\"400,4 pt\""),
    ];
    assert_eq!(
        one(&mut e, &mut h, rawp(sid::MOVE_RESIZE_WINDOW, &size, 0, 0)),
        0
    );
    assert_eq!((h.win.height, h.win.width), (301.0, 400.0));
    let mut timer = rawp(sid::INSTALL_ON_TIMER, &[c("1"), calc(&h, "3 / 2")], 0, 0);
    timer.raw[6..9].copy_from_slice(&[2, 1, 7]);
    assert_eq!(one(&mut e, &mut h, timer), 0);
    assert_eq!(e.timer.as_ref().map(|t| t.interval), Some(1.5));
    one(&mut e, &mut h, to_field(NAME, false));
    let sel = [calc(&h, "5 / 2"), calc(&h, "7 / 2")];
    assert_eq!(one(&mut e, &mut h, rawp(sid::SET_SELECTION, &sel, 0, 0)), 0);
    assert_eq!(h.win.selection, (1, 2));
    // SCR-11 §2.2: repetition 1,9 is 1; 0 is shown by no object.
    let near = to_object(&h, "Age", Some("19 / 10"));
    assert_eq!(one(&mut e, &mut h, near), 0);
    let none = to_object(&h, "Age", Some("0"));
    assert_eq!(one(&mut e, &mut h, none), 102);
}

/// CAL-34 §2.1, SCR-12 §2.2: a field entered by any step has its insertion
/// point at its own end, not the selection of the field left; the copy
/// that follows takes nothing.
#[test]
fn a_field_entered_has_its_own_selection() {
    let mut h = TestHost::new(PEOPLE);
    with_fields(&mut h);
    let mut e = Engine::new(vec![]);
    let next = || rawp(sid::NEXT_FIELD, &[], 0, 0);
    let object = to_object(&h, "City", None);
    for enter in [object, next()] {
        let other = if enter.id == sid::NEXT_FIELD {
            AGE
        } else {
            NAME
        };
        one(&mut e, &mut h, to_field(other, true));
        assert_ne!(h.win.selection.1, 0);
        assert_eq!(one(&mut e, &mut h, enter), 0);
        assert_eq!(h.win.field, Some(field(CITY)));
        assert_eq!(h.win.selection, (5, 0), "Paris");
        assert_eq!(one(&mut e, &mut h, rawp(sid::CUT, &[], 0, 0)), 0);
        assert_eq!(h.db.tables[0].records[0].values[&CITY], "Paris");
    }
}

/// SCR-12 §2.5: Go to Field and Select All count the characters of the
/// edit box, those Cut and Copy take: here a leading 0 is shown.
#[test]
fn select_all_counts_the_edit_box() {
    let mut h = TestHost::new(PEOPLE);
    with_fields(&mut h);
    let day = fmp12::schema::DataType::Date;
    h.db.tables[0].fields[1].data_type = day;
    decimal_comma(&mut h);
    let stored = ["1/2/2026", "03/04/26"];
    for raw in stored {
        h.db.tables[0].records[0].values.insert(AGE, raw.into());
        let shown = h.db.edit_text(T, AGE, raw);
        let mut e = Engine::new(vec![]);
        for s in [to_field(AGE, true), rawp(sid::SELECT_ALL, &[], 0, 0)] {
            assert_eq!(one(&mut e, &mut h, s), 0);
            assert_eq!(h.win.selection, (0, shown.chars().count()));
        }
        h.win.leave_field();
    }
}

/// SCR-11 §2.2 (N06), SCR-12 §2.5.1: a field the layout does not show is
/// 102 with no field active, and the steps that name it change nothing.
#[test]
fn a_field_off_the_layout_is_102() {
    let mut h = TestHost::new(PEOPLE);
    with_fields(&mut h);
    h.db.layouts[0].objects.truncate(2);
    let mut e = Engine::new(vec![]);
    one(&mut e, &mut h, to_field(NAME, false));
    assert_eq!(one(&mut e, &mut h, to_field(CITY, false)), 102);
    assert_eq!(h.win.field, None);
    let all = 0x1000;
    let selections = [sid::SET_SELECTION, sid::CHECK_SELECTION];
    for id in [sid::CUT, sid::COPY, sid::CLEAR]
        .into_iter()
        .chain(selections)
    {
        let s = raw_step(id, T, CITY, &[c("1")], all);
        assert_eq!(one(&mut e, &mut h, s), 102, "{id}");
        assert_eq!(h.win.field, None);
    }
    assert_eq!(h.db.tables[0].records[0].values[&CITY], "Paris");
}

/// APP-04 §2.2: Undo does not reach what was typed before the field was
/// left.
#[test]
fn undo_stops_where_the_field_was_left() {
    let mut h = TestHost::new(PEOPLE);
    with_fields(&mut h);
    let mut e = Engine::new(vec![]);
    let insert = raw_step(id::INSERT_TEXT, T, NAME, &[], 0);
    let mut insert = Step {
        params: StepParams::InsertText {
            target: Target::Field(field(NAME)),
            text: "x".into(),
            select: false,
        },
        ..insert
    };
    insert.options = 0;
    assert_eq!(one(&mut e, &mut h, insert), 0);
    assert_eq!(h.db.tables[0].records[0].values[&NAME], "Annx");
    for f in [CITY, NAME] {
        one(&mut e, &mut h, to_field(f, false));
    }
    one(&mut e, &mut h, rawp(sid::UNDO_REDO, &[], 0, 0));
    assert_eq!(h.db.tables[0].records[0].values[&NAME], "Annx");
}

/// CAL-11 §2.6, §2.8: Set Field with a plain result takes the formats of
/// the old value out; Replace Field Contents keeps those of its result.
#[test]
fn a_set_value_brings_its_own_formats() {
    let mut h = TestHost::new(PEOPLE);
    with_fields(&mut h);
    let styled = |h: &TestHost, r| h.db.tables[0].styled(r, NAME).is_some();
    let bold = "TextStyleAdd ( \"Ann\" ; Bold )";
    let set = |value| {
        step(
            id::SET_FIELD,
            StepParams::SetField {
                field: Some(field(NAME)),
                value: Some(value),
                repetition: None,
            },
        )
    };
    let mut e = Engine::new(vec![]);
    let (styles, plain) = (set(calc(&h, bold)), set(calc(&h, "\"Ann\"")));
    assert_eq!(one(&mut e, &mut h, styles), 0);
    assert!(styled(&h, 0));
    assert_eq!(one(&mut e, &mut h, plain), 0);
    assert!(!styled(&h, 0));
    let mut replace = raw_step(id::REPLACE_FIELD_CONTENTS, T, NAME, &[calc(&h, bold)], 0);
    set_byte(&mut replace, 1, 3);
    assert_eq!(one(&mut e, &mut h, replace), 0);
    assert!(styled(&h, 0) && styled(&h, 3));
}

/// CAL-33 §2.2, §2.4: the layout's occurrence (not its table), its number
/// without folders, and in Find mode the requests in place of records.
#[test]
fn the_windows_get_functions() {
    let mut h = TestHost::new(PEOPLE);
    with_fields(&mut h);
    h.db.occurrences[0].name = "Persons".into();
    let folder = |id, flags| fmp12::layouts::Layout {
        id,
        flags,
        name: "F".into(),
        ..Default::default()
    };
    use fmp12::layouts::setup::{FOLDER, FOLDER_END};
    h.db.layouts.insert(0, folder(8, FOLDER));
    h.db.layouts.insert(2, folder(9, FOLDER_END));
    h.win.host.file_name = "Test".into();
    let what = "Get ( LayoutTableName ) & \"|\" & Get ( LayoutName ) & \"|\" & \
                Get ( LayoutNumber ) & \"|\" & Get ( WindowMode ) & \"|\" & Get ( FileName )";
    let mut e = Engine::new(vec![]);
    assert_eq!(get(&mut e, &mut h, what), "Persons|People|1|0|Test");
    // The same with no script running: a layout calculation (CAL-32).
    let mut w = h.win.clone();
    w.mode = Mode::Find;
    w.found = Default::default();
    h.db.windows.front = engine::Front(Some(Arc::new(FrontWindow(w))));
    let v = h.db.eval_source(what, T, T, Some(0));
    assert_eq!(v.to_text(), "Persons|People|1|1|Test");
    // Go to Layout by number counts as LayoutNumber does.
    let second = step(
        id::GO_TO_LAYOUT,
        StepParams::GoToLayout {
            dest: LayoutDest::NumberByCalc(c("2")),
            animation: 0,
        },
    );
    assert_eq!(one(&mut e, &mut h, second), 0);
    assert_eq!(h.win.layout, 2);
    h.win.layout = 1;
    // One request; the second of two is the current one.
    let counts = "Get ( FoundCount ) & Get ( RecordNumber ) & Get ( RecordID )";
    assert_eq!(one(&mut e, &mut h, find_mode()), 0);
    assert_eq!(get(&mut e, &mut h, counts), "111");
    assert_eq!(one(&mut e, &mut h, plain(id::NEW_RECORD)), 0);
    assert_eq!(get(&mut e, &mut h, counts), "221");
}

/// SCR-04 §2.3 (669): Enter Find Mode makes the first field of the tab
/// order active; CAL-34 §2.1: back in Browse mode none is.
#[test]
fn find_mode_enters_the_first_field_and_browse_none() {
    let mut h = TestHost::new(PEOPLE);
    with_fields(&mut h);
    h.db.layouts[0].tab_order = vec![3, 1, 2];
    let mut e = Engine::new(vec![]);
    one(&mut e, &mut h, find_mode());
    assert_eq!(h.win.field, Some(field(CITY)));
    let browse = StepParams::Mode { pause: false };
    one(&mut e, &mut h, step(id::ENTER_BROWSE_MODE, browse));
    assert_eq!((h.win.mode, h.win.field), (Mode::Browse, None));
}

/// SCR-12 F10: Go to Next and Previous Field follow the tab order.
#[test]
fn next_field_follows_the_tab_order() {
    let mut h = TestHost::new(PEOPLE);
    with_fields(&mut h);
    h.db.layouts[0].tab_order = vec![2, 3, 1];
    let mut e = Engine::new(vec![]);
    let mut seen = Vec::new();
    for id in [sid::NEXT_FIELD; 4]
        .into_iter()
        .chain([sid::PREVIOUS_FIELD])
    {
        one(&mut e, &mut h, rawp(id, &[], 0, 0));
        seen.push(h.win.field.unwrap().field);
    }
    assert_eq!(seen, [AGE, CITY, NAME, AGE, NAME]);
}

/// SCR-10 §2.4 (C07), REC-07 §2.1: a script whose blocks are not closed, or
/// overlap, is not saved.
#[test]
fn unbalanced_blocks_are_not_saved() {
    let s = |ids: &[u16]| ids.iter().map(|i| plain(*i)).collect::<Vec<_>>();
    use crate::steps::sid::{COMMIT_TRANSACTION as CT, OPEN_TRANSACTION as OT};
    use fmp12::scripts::id::{ELSE, ELSE_IF, END_IF, END_LOOP, IF, LOOP};
    let good: [&[u16]; 3] = [
        &[],
        &[IF, ELSE_IF, ELSE, LOOP, END_LOOP, END_IF],
        &[OT, IF, END_IF, CT, OT, CT],
    ];
    for g in good {
        assert_eq!(check_transaction_blocks(&s(g)), Ok(()), "{g:?}");
    }
    let bad: [(&[u16], usize); 7] = [
        (&[IF], 0),
        (&[END_IF], 0),
        (&[LOOP, IF, END_LOOP, END_IF], 2),
        (&[LOOP, ELSE, END_LOOP], 1),
        (&[LOOP, IF, END_IF], 0),
        (&[OT, IF, CT, END_IF], 2),
        (&[OT, IF, OT, CT, END_IF, CT], 2),
    ];
    for (b, at) in bad {
        assert_eq!(invalid_step(&s(b)), Some(at), "{b:?}");
        assert!(check_transaction_blocks(&s(b)).is_err());
    }
}

/// SCR-21 §4: `Get ( LastMessageChoice )` is the button's own number when
/// one before it has no label.
#[test]
fn an_unlabelled_button_keeps_the_numbers() {
    let mut h = TestHost::new(PEOPLE);
    let button = |label: Option<&str>| DialogButton {
        label: label.map(c),
        commit: false,
    };
    let dialog = step(
        id::SHOW_CUSTOM_DIALOG,
        StepParams::ShowCustomDialog {
            title: None,
            message: None,
            buttons: vec![button(Some("\"A\"")), button(None), button(Some("\"C\""))],
            inputs: Default::default(),
        },
    );
    h.answers.push_back(DialogAnswer {
        button: 2,
        inputs: vec![],
    });
    let e_c = exit_c(&h, "Get ( LastMessageChoice )");
    let (_, o) = go(&mut h, vec![dialog, e_c]);
    assert_eq!(h.dialogs[0].buttons, ["A", "C"]);
    assert_eq!(o.result.to_text(), "3");
}

/// SCR-15 §2.1: without « Specify sort order » the stored keys sort
/// nothing.
#[test]
fn sort_without_restore_ignores_its_keys() {
    let sort = |restore| {
        let keys = vec![(field(NAME), SortOrder::Descending).into()];
        let params = StepParams::Sort {
            dialog: false,
            restore,
            keys,
        };
        step(id::SORT, params)
    };
    for (restore, first) in [(false, "Ann"), (true, "Dee")] {
        let mut h = TestHost::new(PEOPLE);
        one(&mut Engine::new(vec![]), &mut h, sort(restore));
        assert_eq!(h.names()[0], first);
    }
}

/// FND-04 §2.8 (M04): while the sort order is kept, a record a script makes
/// goes to its place.
#[test]
fn a_new_record_is_sorted_when_the_order_is_kept() {
    for kept in [false, true] {
        let mut h = TestHost::new(PEOPLE);
        (h.win.sorted, h.win.sort_kept) = (true, kept);
        h.win.sort = SortedBy::all(T, &[SortKey::new(T, NAME, SortOrder::Ascending)]);
        let mut e = Engine::new(vec![]);
        for s in [
            plain(id::NEW_RECORD),
            set_field(NAME, "\"Abe\""),
            plain(id::COMMIT),
        ] {
            assert_eq!(one(&mut e, &mut h, s), 0);
        }
        assert_eq!(h.win.sort_stale, kept);
    }
}

/// CAL-32 (G): a window left of or above the screen has a negative
/// position; its content follows its size, a new window's too.
#[test]
fn window_position_and_content() {
    let mut h = TestHost::new(PEOPLE);
    (h.win.width, h.win.height) = (600.0, 500.0);
    h.win.host.content = Some((590.0, 400.0));
    let args = |t: &str| {
        let own = ["\"w\"", "400", "300", t, t];
        own.map(|s| calc(&TestHost::new(PEOPLE), s))
    };
    let what = "Get ( WindowTop ) & \"|\" & Get ( WindowLeft ) & \"|\" & \
                Get ( WindowContentHeight ) & \"|\" & Get ( WindowContentWidth )";
    let mut e = Engine::new(vec![]);
    one(
        &mut e,
        &mut h,
        rawp(sid::MOVE_RESIZE_WINDOW, &args("0 - 12"), 0, 0),
    );
    assert_eq!(get(&mut e, &mut h, what), "-12|-12|300|290");
    one(&mut e, &mut h, rawp(sid::NEW_WINDOW, &args("5"), 0, 0));
    assert_eq!(get(&mut e, &mut h, what), "5|5|300|290");
}

/// SCR-16 W04: a window with an empty title is not in WindowNames.
#[test]
fn window_names_without_empty_titles() {
    let mut h = TestHost::new(PEOPLE);
    h.win.name = "One".into();
    let mut e = Engine::new(vec![]);
    let two = [calc(&h, "\"Two\"")];
    one(&mut e, &mut h, rawp(sid::NEW_WINDOW, &two, 0, 0));
    let title = [calc(&h, "\"\""), calc(&h, "\"\"")];
    one(&mut e, &mut h, rawp(sid::SET_WINDOW_TITLE, &title, 0, 0));
    assert_eq!(get(&mut e, &mut h, "WindowNames"), "One");
}

/// SCR-16 §2.2: Select Window, « Current file only », does not raise
/// another file's window (112).
#[test]
fn select_window_in_the_current_file_only() {
    struct Two(TestHost, usize);
    impl Host for Two {
        fn db(&mut self) -> &mut Database {
            &mut self.0.db
        }
        fn window(&mut self) -> &mut Window {
            &mut self.0.win
        }
        fn error(&mut self, _: &Step, _: u32) -> bool {
            true
        }
        fn raise_window(&mut self, _: &str) -> bool {
            self.1 += 1;
            true
        }
    }
    let mut h = Two(TestHost::new(PEOPLE), 0);
    let name = [calc(&h.0, "\"theirs\"")];
    let mut e = Engine::new(vec![]);
    let s = |o| rawp(sid::SELECT_WINDOW, &name, o, 1);
    assert_eq!(e.run_step(&mut h, &s(0x8000_0000)).last_error, 112);
    assert_eq!(e.run_step(&mut h, &s(0)).last_error, 0);
    assert_eq!(h.1, 1);
}

/// SCR-18 §2.4: Change Password with neither password set is 0.
#[test]
fn change_password_without_passwords() {
    let mut h = TestHost::new(PEOPLE);
    let s = rawp(crate::accounts::CHANGE_PASSWORD, &[], 0x80, 0);
    assert_eq!(one(&mut Engine::new(vec![]), &mut h, s), 0);
}

/// CAL-40 §2.3: the Data Viewer's `$` variables last from one evaluation
/// to the next.
#[test]
fn data_viewer_locals_persist() {
    let mut h = TestHost::new(PEOPLE);
    let mut e = Engine::new(vec![]);
    get(&mut e, &mut h, "Let ( $a = 5 ; $a )");
    assert_eq!(get(&mut e, &mut h, "$a + 1"), "6");
}

/// SCR-25 §2.2 (J01): 116 on a layout with no web viewer, whatever has the
/// name; without a name, the layout's web viewer.
#[test]
fn web_steps_need_a_web_viewer() {
    let mut h = TestHost::new(PEOPLE);
    with_fields(&mut h);
    let mut e = Engine::new(vec![]);
    for name in ["\"Name\"", "\"\""] {
        let s = rawp(sid::SET_WEB_VIEWER, &[calc(&h, name)], 0x80, 2);
        assert_eq!(one(&mut e, &mut h, s), 116);
    }
    h.db.layouts[0].objects.push(LayoutObject {
        id: 9,
        kind: kind::EXTERNAL,
        external: Some((fmp12::layouts::WEB_VIEWER, 0)),
        name: "web".into(),
        ..Default::default()
    });
    let s = rawp(sid::SET_WEB_VIEWER, &[calc(&h, "\"\"")], 0x80, 2);
    // The default host has no web viewer to drive: not 116 any more.
    assert_ne!(one(&mut e, &mut h, s), 116);
}

/// LAY-02 §2.9: a popover is inside its button; containers are listed as in
/// LayoutObjectNames, back to front; isFrontTabPanel is isFrontPanel.
#[test]
fn nested_layout_objects() {
    let mut h = TestHost::new(PEOPLE);
    let o = |id, kind, name: &str, parent| LayoutObject {
        id,
        kind,
        name: name.into(),
        parent,
        ..Default::default()
    };
    // Front to back.
    h.db.layouts[0].objects = vec![
        o(9, kind::BUTTON, "n9", Some(7)),
        o(8, kind::BUTTON, "n8", Some(7)),
        o(7, kind::BUTTON_BAR, "n7", None),
        o(6, kind::POPOVER, "n6", None),
        LayoutObject {
            popover: Some(6),
            ..o(5, kind::POPOVER_BUTTON, "n5", None)
        },
        o(3, kind::FIELD, "n3", Some(2)),
        o(2, kind::TAB_PANEL, "n2", Some(1)),
        LayoutObject {
            active_child: Some(2),
            ..o(1, kind::TAB_CONTROL, "n1", None)
        },
    ];
    let mut e = Engine::new(vec![]);
    let mut a = |name: &str, at: &str| {
        let src = format!("GetLayoutObjectAttribute ( \"{name}\" ; \"{at}\" )");
        get(&mut e, &mut h, &src).replace(['\r', '\n'], " ")
    };
    assert_eq!(a("n6", "enclosingObject"), "n5");
    assert_eq!(a("n5", "containedObjects"), "n6 < >");
    assert_eq!(a("n7", "containedObjects"), "n8 n9");
    assert_eq!(a("n1", "containedObjects"), "n2 < n3 >");
    assert_eq!(a("n2", "isFrontTabPanel"), "1");
    assert_eq!(a("n3", "isFrontTabPanel"), "0");
}

/// LAY-03 §2.1, LAY-09 §2.2 (M02–M04), LAY-05 §2.2: "content" is what the
/// object shows, and a hide calculation has its `Self`.
#[test]
fn content_as_shown() {
    let mut h = TestHost::new(PEOPLE);
    decimal_comma(&mut h);
    with_fields(&mut h);
    h.db.tables[0].records[0].values.insert(AGE, "1,5".into());
    let mut f = fmp12::formats::Format::new_default();
    f.fmt.number.style = cal01::display::NumberStyle::Decimal;
    f.fmt.number.decimals = Some(2);
    f.fmt.number.decimal_sep = ',';
    let hide = calc(&h, "Self > 1");
    let age = &mut h.db.layouts[0].objects[1];
    age.format = Some(f);
    age.hide = Some(hide.0);
    h.db.layouts[0].objects.push(LayoutObject {
        id: 9,
        kind: kind::TEXT,
        name: "txt".into(),
        text: Some("K={{1015}} L={{1020}} V=<<$$v>> <<Name>>".into()),
        ..Default::default()
    });
    let mut e = Engine::new(vec![]);
    let content = |e: &mut Engine, h: &mut TestHost, n: &str| {
        let src = format!("GetLayoutObjectAttribute ( \"{n}\" ; \"content\" )");
        get(e, h, &src)
    };
    assert_eq!(content(&mut e, &mut h, "Age"), "1,50");
    let hidden = "GetLayoutObjectAttribute ( \"Age\" ; \"isObjectHidden\" )";
    assert_eq!(get(&mut e, &mut h, hidden), "1");
    one(&mut e, &mut h, var("$$v", "\"VAL\""));
    h.win.current = 1;
    assert_eq!(content(&mut e, &mut h, "txt"), "K=? L=2 V=VAL Bob");
}

/// FND-05, PRN-01 §2.2: in Preview, what changes the found set or the
/// layout has its pages counted again.
#[test]
fn preview_pages_follow_the_found_set() {
    struct Pages(TestHost);
    impl Host for Pages {
        fn db(&mut self) -> &mut Database {
            &mut self.0.db
        }
        fn window(&mut self) -> &mut Window {
            &mut self.0.win
        }
        fn preview_pages(&mut self) -> usize {
            // One page per record, two on the second layout.
            self.0.win.found.len() * self.0.win.layout as usize
        }
    }
    let mut h = Pages(TestHost::new(PEOPLE));
    let last = || {
        step(
            id::GO_TO_RECORD,
            StepParams::GoToRecord {
                dest: RecordDest::Last,
                exit_after_last: false,
                dialog: false,
            },
        )
    };
    let mut e = Engine::new(vec![]);
    let preview = step(id::ENTER_PREVIEW_MODE, StepParams::Mode { pause: false });
    e.run_step(&mut h, &preview);
    e.run_step(&mut h, &last());
    assert_eq!(h.0.win.page, 3);
    let to = step(
        id::GO_TO_LAYOUT,
        StepParams::GoToLayout {
            dest: LayoutDest::Layout(2),
            animation: 0,
        },
    );
    e.run_step(&mut h, &to);
    e.run_step(&mut h, &last());
    assert_eq!(h.0.win.page, 7);
}

/// REC-07 X32: the step's name in the interface's language.
#[test]
fn the_error_location_is_in_the_interfaces_language() {
    let mut h = TestHost::new(PEOPLE);
    let steps = |h: &TestHost| {
        vec![
            set_field(99, "1"),
            exit_c(h, "GetValue ( Get ( LastErrorLocation ) ; 2 )"),
        ]
    };
    for (english, name) in [(false, "Définir rubrique"), (true, "Set Field")] {
        fmstore::english::set_english(english);
        let s = steps(&h);
        let (_, o) = go(&mut h, s);
        assert_eq!(o.result.to_text(), name);
    }
}

/// SCR-D2 R13, SCR-11 §2.2: with no fixed repetition, Go to Field goes to
/// the one its formula gives; a fixed one wins; past the last is 102.
#[test]
fn go_to_field_evaluates_its_repetition() {
    let mut h = TestHost::new(PEOPLE);
    with_fields(&mut h);
    let mut e = Engine::new(vec![]);
    for (fixed, formula, error) in [(0, "2 - 1", 0), (0, "5", 102), (0, "0", 102), (1, "5", 0)] {
        let mut s = to_field(CITY, false);
        if let StepParams::GoToField { field: Some(f), .. } = &mut s.params {
            f.repetition = fixed;
        }
        s.raw_params.set_calc(10, Some(&calc(&h, formula)));
        assert_eq!(one(&mut e, &mut h, s), error, "{fixed} {formula}");
        let at = h.win.field.map(|f| f.repetition);
        assert_eq!(at, (error == 0).then_some(1));
    }
}
