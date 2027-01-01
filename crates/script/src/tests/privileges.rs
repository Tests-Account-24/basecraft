//! SEC-02: the account's privileges on every step that changes or gives
//! out data.

use super::steps::{go, rawp};
use super::*;
use crate::steps::sid;
use fmp12::scripts::LayoutDest;
use fmp12::security::{self, NO_ACCESS};

/// An account of a copy of [Read-Only Access] changed by `change`.
pub(super) fn access(change: impl FnOnce(&mut fmp12::security::PrivilegeSet)) -> engine::Access {
    use fmp12::security::{Account, Security};
    let blank = include_bytes!("../../../fmp12/assets/blank.fmp12").to_vec();
    let mut sec = Security::load(&fmp12::File::from_bytes(blank).unwrap()).unwrap();
    let mut set = sec.sets[2].clone();
    change(&mut set);
    let id = sec.add_set(set);
    sec.add_account(Account::new("v", "test123", id));
    engine::Access {
        session: Some(sec.login("v", "test123").unwrap()),
        ..Default::default()
    }
}

fn viewer() -> TestHost {
    let mut h = TestHost::new(PEOPLE);
    h.db.access = access(|_| {});
    h
}

fn records(id: u16, dialog: bool) -> Step {
    let count = None;
    step(id, StepParams::Records { dialog, count })
}

/// §2.4: 200 and nothing deleted, with the dialog too.
#[test]
fn deletes_need_the_privilege() {
    let mut truncate = rawp(sid::TRUNCATE_TABLE, &[], 0x80, 1);
    truncate.raw[6..10].copy_from_slice(&[3, 2, 0x80, (T - 128) as u8]);
    for s in [
        records(id::DELETE_ALL_RECORDS, false),
        records(id::DELETE_ALL_RECORDS, true),
        records(id::DELETE_RECORD, false),
        truncate,
    ] {
        let mut h = viewer();
        let (_, o) = go(&mut h, vec![s.clone()]);
        // Truncate Table has its own code (FileMaker 26).
        let code = if s.id == sid::TRUNCATE_TABLE { 9 } else { 200 };
        assert_eq!(o.last_error, code, "{}", s.id);
        assert_eq!((h.db.tables[0].records.len(), h.win.found.len()), (4, 4));
    }
}

/// A full-access script's own steps run with [Full Access], those of the
/// script it calls with the account's set (CAL-30 v1.1 G21); after it the
/// account's privileges hold again.
#[test]
fn full_access_script_is_not_refused() {
    let mut h = viewer();
    let mut e = Engine::new(vec![
        script(1, vec![set_field(CITY, "\"Lyon\""), perform(2, None)]),
        script(2, vec![set_field(NAME, "\"Zed\"")]),
    ]);
    e.full_access.insert(1);
    let o = e.perform(&mut h, 1, None);
    assert_eq!(o.last_error, 200);
    let r = &h.db.tables[0].records[0].values;
    assert_eq!((&*r[&CITY], &*r[&NAME]), ("Lyon", "Ann"));
    assert!(!h.db.full_access());
}

/// FileMaker 26: a layout with no access, chosen in the list, is entered
/// with no error, and nothing of it is seen; by its name it is not found.
#[test]
fn go_to_layout_without_access() {
    let mut h = TestHost::new(PEOPLE);
    h.db.access = access(|s| s.set_item(security::LAYOUTS, Some(2), NO_ACCESS, 0));
    let mut other = h.db.tables[0].clone();
    other.id = T + 1;
    h.db.tables.push(other);
    h.db.occurrences.push(fmp12::graph::TableOccurrence {
        id: T + 1,
        name: "Other".into(),
        base_table: T + 1,
        ..Default::default()
    });
    let l = &mut h.db.layouts[1];
    l.table_occurrence = 0x104000 | u64::from(T + 1);
    l.objects = vec![fmp12::layouts::LayoutObject {
        id: 5,
        kind: 1,
        name: "Secret".into(),
        field: Some((0x104000 | u64::from(T + 1), u64::from(NAME), 1)),
        ..Default::default()
    }];
    h.win.found = vec![1, 2].into();
    let to = |dest| {
        step(
            id::GO_TO_LAYOUT,
            StepParams::GoToLayout { dest, animation: 0 },
        )
    };
    // By its name it is not found; its number is no layout's.
    let name = h.db.layouts[1].name.clone();
    let by_name = LayoutDest::NameByCalc(super::steps::calc(&h, &format!("\"{name}\"")));
    let by_number = LayoutDest::NumberByCalc(super::steps::calc(&h, "2"));
    for (dest, code) in [(by_name, 105), (by_number, 105)] {
        let (_, o) = go(&mut h, vec![to(dest)]);
        assert_eq!((o.last_error, h.win.layout), (code, 1));
        assert_eq!(h.win.found[..], [1, 2]);
    }
    let (_, o) = go(&mut h, vec![to(LayoutDest::Layout(2))]);
    assert_eq!((o.last_error, h.win.layout), (0, 2));
    assert_eq!(h.win.found.len(), 4);
    // Nothing of it is told: its name, its objects, their fields.
    let seen = "Get ( LayoutName )         & GetLayoutObjectAttribute ( \"Secret\" ; \"content\" )         & GetLayoutObjectAttribute ( \"Secret\" ; \"objectType\" )";
    let show = |h: &mut TestHost| {
        let c = super::steps::calc(h, seen);
        let s = step(id::EXIT_SCRIPT, StepParams::ExitScript(Some(c)));
        go(h, vec![s]).1.result.to_text()
    };
    assert_eq!(show(&mut h), "");
    let object = step(
        id::GO_TO_OBJECT,
        StepParams::GoToObject {
            name: Some(super::steps::calc(&h, "\"Secret\"")),
            repetition: None,
        },
    );
    let (_, o) = go(&mut h, vec![object]);
    assert_eq!((o.last_error, h.win.field), (116, None));
    let copy = rawp(sid::COPY, &[], crate::steps::bit::SELECT, 0);
    let (e, _) = go(&mut h, vec![copy]);
    assert_eq!(e.clipboard.as_deref().unwrap_or(""), "");
    // The same with access, so that the test proves something.
    h.db.access = engine::Access::default();
    assert_eq!(show(&mut h), format!("{name}Annfield"));
}

/// An account that may change every record, without access to layout 2
/// (of the four People layouts here); what is in another script than the
/// layout's is the account's own.
fn layout_two_denied() -> TestHost {
    let mut h = TestHost::new(PEOPLE);
    let mut third = h.db.layouts[0].clone();
    (third.id, third.name) = (3, "Third".into());
    h.db.layouts.push(third);
    h.db.access = access(|s| {
        s.records = Some(security::RecordAccess::ALL);
        s.tables.clear();
        for l in [1, 3] {
            s.set_item(security::LAYOUTS, Some(l), security::MODIFIABLE, 3);
        }
        s.set_item(security::LAYOUTS, Some(2), NO_ACCESS, 0);
    });
    h
}

fn to_layout(dest: LayoutDest) -> Step {
    step(
        id::GO_TO_LAYOUT,
        StepParams::GoToLayout { dest, animation: 0 },
    )
}

/// `Get ( LastError )` after each of `steps`, then `calc`.
fn errors_then(h: &mut TestHost, steps: Vec<Step>, calc: &str) -> String {
    let mut all = vec![step(id::SET_ERROR_CAPTURE, StepParams::Switch(true))];
    for s in steps {
        all.push(s);
        let c = "$e & Get ( LastError ) & \" \"";
        all.push(super::steps::var_c(h, "$e", c));
    }
    all.push(super::steps::exit_c(h, &format!("$e & {calc}")));
    go(h, all).1.result.to_text()
}

/// FileMaker 26: the layouts of no access are not in LayoutNames nor
/// LayoutIDs, and by number they do not count (too high a number: 105).
#[test]
fn layouts_without_access_are_not_counted() {
    let mut h = layout_two_denied();
    let by = |h: &TestHost, n: &str| to_layout(LayoutDest::NumberByCalc(super::steps::calc(h, n)));
    let steps = vec![by(&h, "2"), by(&h, "3")];
    let seen = "Get ( LayoutName ) & \"|\" & Get ( LayoutNumber ) & \"|\" \
        & LayoutNames ( \"\" ) & \"|\" & LayoutIDs ( \"\" )";
    assert_eq!(
        errors_then(&mut h, steps, seen),
        "0 105 Third|2|People\rThird|1\r3"
    );
    h.db.access = engine::Access::default();
    let steps = vec![by(&h, "2"), by(&h, "3")];
    assert_eq!(
        errors_then(&mut h, steps, seen),
        "0 0 Third|3|People\rPeople List\rThird|1\r2\r3"
    );
}

/// FileMaker 26, on a layout of no access: its name is empty, its number
/// and its access 0; its table, the counts and the records are given;
/// Set Field, Find and the moves work; New Record 200, Go to Field 9,
/// Save Records as PDF 3.
#[test]
fn steps_on_a_layout_without_access() {
    let mut h = layout_two_denied();
    let pdf = || rawp(sid::SAVE_AS_PDF, &[], 0x80, 1);
    let to_field = step(
        id::GO_TO_FIELD,
        StepParams::GoToField {
            field: Some(field(NAME)),
            select: false,
        },
    );
    let steps = vec![
        to_layout(LayoutDest::Layout(2)),
        set_field(CITY, "\"Lyon\""),
        plain(id::NEW_RECORD),
        to_field,
        pdf(),
        plain(id::SHOW_ALL),
        rawp(sid::VIEW_AS, &[], 2, 3),
    ];
    let seen = "Get ( LayoutName ) & \"|\" & Get ( LayoutNumber ) & \"|\" \
        & Get ( LayoutTableName ) & \"|\" & Get ( LayoutAccess ) & \"|\" & Get ( RecordAccess ) \
        & \"|\" & Get ( FoundCount ) & \"|\" & Get ( RecordNumber ) & \"|\" & People::City \
        & \"|\" & Get ( ActiveFieldName )";
    assert_eq!(
        errors_then(&mut h, steps, seen),
        "0 0 200 9 3 0 0 |0|People|0|2|4|1|Lyon|"
    );
    assert_eq!((h.win.layout, h.db.tables[0].records.len()), (2, 4));
    // A layout with access takes the record.
    let steps = vec![to_layout(LayoutDest::Layout(3)), plain(id::NEW_RECORD)];
    assert_eq!(errors_then(&mut h, steps, "Get ( FoundCount )"), "0 0 5");
}

/// FileMaker 26: a script comes back to its « original layout », and New
/// Window and Go to Related Record open one, without access to it.
#[test]
fn other_ways_to_a_layout_without_access() {
    let mut h = layout_two_denied();
    h.win = Window::new(&h.db, 2);
    let steps = vec![
        to_layout(LayoutDest::Layout(1)),
        to_layout(LayoutDest::Original),
    ];
    assert_eq!(errors_then(&mut h, steps, "Get ( LayoutNumber )"), "0 0 0");
    assert_eq!(h.win.layout, 2);

    let on_two = |id: u16, options: u32| {
        let mut s = rawp(id, &[], options, 5);
        s.raw[6..9].copy_from_slice(&[2, 1, 2]);
        let lo = T - 128;
        let to = vec![3, 0xD0, (lo >> 8) as u8, lo as u8];
        s.raw_params.kv.insert((vec![128], 17), to);
        s
    };
    for (s, windows) in [
        (on_two(sid::NEW_WINDOW, 0), 1),
        (on_two(sid::GO_TO_RELATED_RECORD, 0x200_0000), 0),
        (on_two(sid::GO_TO_RELATED_RECORD, 0x202_0000), 1),
    ] {
        h.win = Window::new(&h.db, 1);
        let (e, o) = go(&mut h, vec![s]);
        assert_eq!((o.last_error, h.win.layout), (0, 2));
        assert_eq!(e.windows.len(), windows);
        assert_eq!(h.win.found.len(), 4);
    }
}

/// §2.2: a script with no access does not run, however it is started.
#[test]
fn scripts_need_access() {
    let mut h = TestHost::new(PEOPLE);
    h.db.access = access(|s| s.set_item(security::SCRIPTS, Some(1), NO_ACCESS, 0));
    let steps = vec![var("$$ran", "1")];
    let mut e = Engine::new(vec![script(1, steps.clone()), script(2, steps)]);
    assert_eq!(e.perform(&mut h, 1, None).last_error, engine::PRIVILEGES);
    assert!(e.session.globals.is_empty());
    assert_eq!(e.perform(&mut h, 2, None).last_error, 0);
    assert!(!e.session.globals.is_empty());
}

/// §2.1: « Autoriser l'impression », « l'exportation »; IO-07 §2: the XML
/// copy needs full access.
#[test]
fn output_steps_need_their_right() {
    let mut h = TestHost::new(PEOPLE);
    h.db.access = access(|s| s.set_flag(security::flag::EXPORT | security::flag::PRINT, false));
    for id in [
        sid::EXPORT_FIELD,
        sid::SAVE_AS_EXCEL,
        sid::SAVE_AS_PDF,
        sid::PRINT,
        crate::net::SAVE_AS_JSONL,
        crate::net::SAVE_AS_XML,
    ] {
        let (_, o) = go(&mut h, vec![rawp(id, &[], 0, 0)]);
        assert_eq!(o.last_error, engine::PRIVILEGES, "{id}");
    }
}

/// §2.5: copying a field with no access copies nothing of it.
#[test]
fn copies_leave_unseen_values_out() {
    let mut h = TestHost::new(PEOPLE);
    super::steps::with_fields(&mut h);
    h.db.access = access(|s| {
        let mut t = security::TableAccess {
            access: fmp12::security::RecordAccess::ALL,
            ..Default::default()
        };
        t.fields.insert(CITY, NO_ACCESS);
        s.tables.insert(T, t);
    });
    let (e, _) = go(&mut h, vec![rawp(sid::COPY_ALL_RECORDS, &[], 0, 0)]);
    let all = e.clipboard.unwrap();
    assert!(all.contains("Ann") && !all.contains("Paris"), "{all}");
    let (e, _) = go(&mut h, vec![raw_step(sid::COPY, T, CITY, &[], 0x80)]);
    assert!(!e.clipboard.unwrap_or_default().contains("Paris"));
}

/// « Créer et modif. dans toutes les tables » (§2.2): no delete.
fn creator(h: &mut TestHost) {
    h.db.access = access(|s| {
        s.records = Some(security::RecordAccess {
            delete: security::Level::No,
            ..security::RecordAccess::ALL
        })
    });
}

/// Undoing a creation is no delete: Revert Record takes a new record or a
/// copy away without that privilege, and nothing related to it.
#[test]
fn revert_of_a_new_record_needs_no_delete() {
    for id in [id::NEW_RECORD, id::DUPLICATE_RECORD] {
        let mut h = TestHost::new(PEOPLE);
        creator(&mut h);
        let steps = vec![
            plain(id),
            set_field(NAME, "\"Zed\""),
            plain(id::REVERT_RECORD),
        ];
        let (_, o) = go(&mut h, steps);
        assert_eq!((o.last_error, h.db.tables[0].records.len()), (0, 4));
        assert_eq!(h.names(), ["Ann", "Bob", "Cid", "Dee"]);
        // The privilege still counts for a record that was committed.
        let (_, o) = go(&mut h, vec![records(id::DELETE_RECORD, false)]);
        assert_eq!((o.last_error, h.db.tables[0].records.len()), (200, 4));
    }
    let (mut h, [clients, cto, id, inv]) = cascade_host();
    let set = step(
        id::SET_FIELD,
        StepParams::SetField {
            field: Some(FieldRef {
                to: cto,
                field: id,
                repetition: 1,
            }),
            value: Some(c("1")),
            repetition: None,
        },
    );
    let steps = vec![plain(id::NEW_RECORD), set, plain(id::REVERT_RECORD)];
    let (_, o) = go(&mut h, steps);
    assert_eq!(o.last_error, 0);
    let n = |t| h.db.table(t).unwrap().records.len();
    assert_eq!((n(clients), n(inv)), (2, 2));
}

/// [`lookup_host`] on its Clients layout, the relationship deleting a
/// client's invoices: the Clients table, occurrence and Id, and Invoices.
fn cascade_host() -> (TestHost, [u32; 4]) {
    let (mut h, [inv, ..]) = lookup_host();
    let r = h.db.relationships.last_mut().unwrap();
    *r.raw.last_mut().unwrap() |= fmp12::graph::RIGHT_DELETE;
    let (cto, id) = (r.left, r.predicates[0].left_field);
    let layout = h.db.layouts.iter().find(|l| l.name == "Clients").unwrap();
    h.win = Window::new(&h.db, layout.id);
    let clients = h.db.table_of(cto).unwrap().id;
    (h, [clients, cto, id, inv])
}

/// Truncate Table empties the table chosen and no other, with its dialog
/// or not (🔸 the specs do not say it cascades); Delete All Records does.
#[test]
fn truncate_table_leaves_related_records() {
    for (options, all) in [(0x80, false), (0, false), (0, true)] {
        let (mut h, [clients, _, _, inv]) = cascade_host();
        let mut s = rawp(sid::TRUNCATE_TABLE, &[], options, 1);
        s.raw[6..8].copy_from_slice(&[3, 2]);
        s.raw[8..10].copy_from_slice(&fmp12::save::path_elem(clients));
        if all {
            s = records(id::DELETE_ALL_RECORDS, true);
        }
        let (_, o) = go(&mut h, vec![s]);
        assert_eq!(o.last_error, 0);
        assert_eq!(h.dialogs.len(), usize::from(options == 0));
        let n = |t| h.db.table(t).unwrap().records.len();
        assert_eq!((n(clients), n(inv)), (0, if all { 0 } else { 2 }));
        assert!(h.win.found.is_empty());
    }
}

/// The rights of a set on a table: all of them, `action` limited by `src`.
fn limited(
    db: &Database,
    t: u32,
    action: engine::Action,
    src: &str,
) -> fmp12::security::TableAccess {
    let names = fmp12::calc::FileNames {
        tables: db.tables.iter().map(engine::Table::schema).collect(),
        occurrences: db.occurrences.clone(),
        custom_functions: Vec::new(),
    };
    let mut a = security::TableAccess {
        access: security::RecordAccess::ALL,
        ..Default::default()
    };
    let level = match action {
        engine::Action::View => &mut a.access.view,
        engine::Action::Edit => &mut a.access.edit,
        _ => &mut a.access.delete,
    };
    *level = security::Level::Limited;
    a.limits[action as usize] = Some(security::limit(src, t, &names).unwrap());
    a
}

/// FileMaker 26: a record whose cascade reaches one the account may not
/// delete is not deleted, nor any of the related ones: 200.
#[test]
fn a_cascade_needs_every_records_privilege() {
    for one in [false, true] {
        // Bob, with no invoice, stays too (SCH-05 X48).
        for s in [
            records(id::DELETE_RECORD, false),
            records(id::DELETE_ALL_RECORDS, false),
        ] {
            let (mut h, [clients, _, _, inv]) = cascade_host();
            let name = h.db.table(inv).unwrap().field_by_name("ClientName");
            let name = name.unwrap().id;
            h.db.set_values(inv, 1, &[(name, "mine".into())]);
            let src = if one {
                "Invoices::ClientName = \"mine\""
            } else {
                "0"
            };
            let a = limited(&h.db, inv, engine::Action::Delete, src);
            h.db.access = access(|x| {
                x.records = Some(security::RecordAccess::ALL);
                x.tables.insert(inv, a);
            });
            let n = |h: &TestHost, t| h.db.table(t).unwrap().records.len();
            let (_, o) = go(&mut h, vec![s.clone()]);
            assert_eq!(o.last_error, 200, "{} {one}", s.id);
            assert_eq!((n(&h, clients), n(&h, inv)), (2, 2), "{} {one}", s.id);
            // The engine's own deletion too, where every caller passes.
            assert!(h.db.remove_records(clients, &[0], true).is_empty());
            // With the right on all of them they go.
            h.db.access = access(|x| x.records = Some(security::RecordAccess::ALL));
            h.win.current = 0;
            let (_, o) = go(&mut h, vec![records(id::DELETE_RECORD, false)]);
            assert_eq!((o.last_error, n(&h, inv)), (0, 0));
        }
    }
}

/// FileMaker 26: a limited edit right is judged on the committed record: an
/// edit that ends it goes on until its commit.
#[test]
fn an_open_edit_keeps_its_right() {
    let mut h = TestHost::new(PEOPLE);
    let a = limited(&h.db, T, engine::Action::Edit, "People::Age < 40");
    h.db.access = access(|s| {
        s.tables.insert(T, a);
    });
    let edit = [set_field(AGE, "100"), set_field(NAME, "\"Eve\"")];
    let (_, o) = go(&mut h, [&edit[..], &[plain(id::COMMIT)]].concat());
    assert_eq!(o.last_error, 0);
    assert_eq!(h.db.value(T, 0, NAME).to_text(), "Eve");
    let (_, o) = go(&mut h, vec![set_field(NAME, "\"Zoe\"")]);
    assert_eq!(o.last_error, 200, "committed");
    // Reverted, the right is that of the record as it was.
    h.win.current = 1;
    let (_, o) = go(&mut h, vec![edit[0].clone(), plain(id::REVERT_RECORD)]);
    assert_eq!(o.last_error, 0);
    assert!(h.db.access.open.is_empty());
    assert_eq!(h.db.value(T, 1, AGE).to_text(), "27");
}

/// FileMaker 26: a record the account may not view is neither edited,
/// opened nor duplicated, even with the edit right.
#[test]
fn a_hidden_record_is_not_changed() {
    for s in [
        set_field(NAME, "\"Eve\""),
        plain(sid::OPEN_RECORD),
        plain(id::DUPLICATE_RECORD),
    ] {
        let mut h = TestHost::new(PEOPLE);
        let a = limited(&h.db, T, engine::Action::View, "People::City ≠ \"Paris\"");
        h.db.access = access(|x| {
            x.tables.insert(T, a);
        });
        let (_, o) = go(&mut h, vec![s.clone()]);
        assert_eq!(o.last_error, 200, "{}", s.id);
        let t = &h.db.tables[0];
        assert_eq!((t.records.len(), &*t.records[0].values[&NAME]), (4, "Ann"));
    }
}

/// Show Custom Dialog's input shows nothing of a field the account cannot
/// see, and OK does not empty it; in a full-access script it shows it.
#[test]
fn dialog_inputs_leave_unseen_values_out() {
    let dialog = step(
        id::SHOW_CUSTOM_DIALOG,
        StepParams::ShowCustomDialog {
            title: None,
            message: None,
            buttons: vec![DialogButton {
                label: Some(c("\"OK\"")),
                commit: true,
            }],
            inputs: [
                DialogInput {
                    target: Target::Field(field(CITY)),
                    label: None,
                    password: false,
                },
                DialogInput::default(),
                DialogInput::default(),
            ],
        },
    );
    for (full, shown) in [(false, ""), (true, "Paris")] {
        let mut h = TestHost::new(PEOPLE);
        h.db.access = access(|s| {
            s.records = Some(security::RecordAccess {
                view: security::Level::No,
                ..security::RecordAccess::ALL
            })
        });
        let mut e = Engine::new(vec![script(1, vec![dialog.clone()])]);
        if full {
            e.full_access.insert(1);
        }
        let o = e.perform(&mut h, 1, None);
        assert_eq!(o.last_error, 0);
        assert_eq!(h.dialogs[0].inputs[0].2, shown);
        assert_eq!(h.db.tables[0].records[0].values[&CITY], "Paris");
    }
}

/// CAL-30 §2.3: what a full-access script's step leaves to the host is
/// done with [Full Access] ([`Run::elevates`]), and only that; the design
/// dialogs stay open for the user, whose own set counts: refused.
#[test]
fn full_access_reaches_the_hosts_part() {
    for full in [false, true] {
        let mut h = viewer();
        h.db.access = access(|s| s.set_flag(security::flag::EXPORT, true));
        let excel = rawp(sid::SAVE_AS_EXCEL, &[], 0x80, 0);
        let mut e = Engine::new(vec![script(1, vec![excel, perform(2, None)])]);
        e.scripts
            .push(script(2, vec![rawp(sid::SAVE_AS_EXCEL, &[], 0x80, 0)]));
        if full {
            e.full_access.insert(1);
        }
        let mut run = e.start(&mut h, 1, None);
        let mut answer = Answer::Start;
        // The script it calls runs with the account's set (G21).
        for elevated in [full, false] {
            let Status::Suspended(Suspend::Ui(r)) = run.resume(&mut e, &mut h, answer) else {
                panic!("no request")
            };
            assert_eq!(run.elevates(&e, &r), elevated);
            assert!(!h.db.full_access());
            answer = Answer::Continue;
        }
        for id in crate::steps::DESIGN_DIALOGS
            .into_iter()
            .chain([sid::OPEN_SCRIPT_WORKSPACE])
        {
            e.scripts[0].steps = vec![rawp(id, &[], 0, 0)];
            let o = e.perform(&mut h, 1, None);
            assert_eq!(o.last_error, engine::PRIVILEGES, "{id}");
        }
    }
}

/// « Allow exporting » off: Copy All Records and Save Records as Snapshot
/// Link are refused as Export Records is; Copy Record is not.
#[test]
fn exporting_refused_covers_copy_all_and_snapshot() {
    for (on, code) in [(true, 0), (false, engine::PRIVILEGES)] {
        let mut h = super::datafiles::host(if on { "exp-on" } else { "exp-off" });
        h.h.db.access = access(|s| s.set_flag(security::flag::EXPORT, on));
        h.h.win.host.file_path = "file:/C:/x/People.fmp12".into();
        let mut e = Engine::new(Vec::new());
        let mut go = |id| {
            let s = super::steps::rawp(id, &[], 0, 1);
            e.run_step(&mut h, &s).last_error
        };
        assert_eq!(go(sid::COPY_ALL_RECORDS), code);
        assert_eq!(go(sid::SAVE_AS_SNAPSHOT), code);
        assert_eq!(go(sid::COPY_RECORD), 0);
    }
}
