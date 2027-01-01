//! What a script's deletes, layout changes, sorts and reverts leave of
//! the found sets, the open records and the related records.

use super::steps::{calc, exit_c, go, rawp, var_c};
use super::*;
use crate::steps::sid;

pub(super) fn delete(id: u16) -> Step {
    step(
        id,
        StepParams::Records {
            dialog: false,
            count: None,
        },
    )
}

fn to_layout(l: u32) -> Step {
    step(
        id::GO_TO_LAYOUT,
        StepParams::GoToLayout {
            dest: LayoutDest::Layout(l),
            animation: Default::default(),
        },
    )
}

pub(super) fn to_record(h: &TestHost, n: &str) -> Step {
    step(
        id::GO_TO_RECORD,
        StepParams::GoToRecord {
            dest: RecordDest::ByCalc(calc(h, n)),
            exit_after_last: false,
            dialog: false,
        },
    )
}

fn find(city: &str) -> Step {
    find_step(id::PERFORM_FIND, vec![request(false, &[(CITY, city)])])
}

fn set(to: u32, f: u32, v: &str) -> Step {
    step(
        id::SET_FIELD,
        StepParams::SetField {
            field: Some(FieldRef {
                to,
                field: f,
                repetition: 1,
            }),
            value: Some(c(v)),
            repetition: None,
        },
    )
}

/// [`lookup_host`] on its Clients layout, the relationship deleting the
/// invoices; a portal of the invoices on that layout. With the Clients and
/// Invoices layouts and occurrences.
fn cascade_host() -> (TestHost, [u32; 4]) {
    let (mut h, [inv, ito, ..]) = lookup_host();
    let r = h.db.relationships.last_mut().unwrap();
    *r.raw.last_mut().unwrap() |= fmp12::graph::RIGHT_DELETE;
    let named = |n: &str| h.db.layouts.iter().position(|l| l.name == n).unwrap();
    let (c, i) = (named("Clients"), named("Invoices"));
    let (cl, il) = (h.db.layouts[c].id, h.db.layouts[i].id);
    h.db.layouts[c].objects = vec![fmp12::layouts::LayoutObject {
        portal: Some((ito as u64, 1, 5)),
        ..Default::default()
    }];
    h.win = Window::new(&h.db, cl);
    (h, [inv, ito, cl, il])
}

fn count(h: &TestHost, table: u32) -> usize {
    h.db.table(table).unwrap().records.len()
}

/// SCH-04 « Cascade delete »: a script's deletes take the related records
/// too, and the found sets kept for their layout forget them.
#[test]
fn script_deletes_cascade() {
    for s in [delete(id::DELETE_RECORD), delete(id::DELETE_ALL_RECORDS)] {
        let (mut h, [inv, _, cl, il]) = cascade_host();
        let steps = vec![to_layout(il), to_layout(cl), s, to_layout(il)];
        let (_, o) = go(&mut h, steps);
        assert_eq!(o.last_error, 0);
        // Both invoices were client 1's.
        assert_eq!(count(&h, inv), 0);
        assert!(h.win.found.is_empty());
    }
    // Reverting a new record deletes nothing else.
    let (mut h, [inv, ..]) = cascade_host();
    let (ct, cto) = {
        let (to, t) = layout_table(&h.db, h.win.layout).unwrap();
        (t.id, to)
    };
    let key = h.db.relationships.last().unwrap().predicates[0].left_field;
    let steps = vec![
        plain(id::NEW_RECORD),
        set(cto, key, "1"),
        plain(id::REVERT_RECORD),
    ];
    go(&mut h, steps);
    assert_eq!((count(&h, ct), count(&h, inv)), (2, 2));
}

/// SEC-02 §2.4: an account that may not delete gets 200 from every
/// deleting step, and nothing goes.
#[test]
fn deletes_need_the_privilege() {
    use fmp12::security::{Account, Security, save};
    let f = include_bytes!("../../../fmp12/assets/blank.fmp12").to_vec();
    let f = fmp12::File::from_bytes(f).unwrap();
    let s = Security::load(&f).unwrap();
    let admin = s.login("Admin", "").unwrap();
    let mut new = s.clone();
    new.add_account(Account::new("ro", "test123", 3));
    let f = fmp12::File::from_bytes(save(&f, &admin, &new).unwrap()).unwrap();
    let mut db = Database::load_as(&f, "ro", "test123").unwrap();
    let t = db.tables[0].id;
    db.tables[0].new_record();
    db.tables[0].new_record();
    let layout = db.layouts.iter().find(|l| l.is_layout()).unwrap().id;
    let mut h = TestHost::new(&[]);
    h.win = Window::new(&db, layout);
    h.db = db;
    let mut truncate = rawp(sid::TRUNCATE_TABLE, &[], 0x80, 1);
    truncate.raw[6..8].copy_from_slice(&[3, 2]);
    truncate.raw[8..10].copy_from_slice(&fmp12::save::path_elem(t));
    let mut ask = delete(id::DELETE_ALL_RECORDS);
    ask.params = StepParams::Records {
        dialog: true,
        count: None,
    };
    for s in [
        delete(id::DELETE_RECORD),
        delete(id::DELETE_ALL_RECORDS),
        ask,
        truncate,
    ] {
        let (_, o) = go(&mut h, vec![s.clone()]);
        // Truncate Table has its own code (FileMaker 26).
        let code = match s.id {
            sid::TRUNCATE_TABLE => engine::PRIVILEGES,
            _ => engine::RECORD_DENIED,
        };
        assert_eq!(o.last_error, code, "{}", s.id);
        assert_eq!((count(&h, t), h.win.found.len()), (2, 2), "{}", s.id);
    }
}

/// SCR-11 §2.1: coming back to a layout shows its found set, sort and
/// current record as they were left; layouts of one occurrence share them.
#[test]
fn layouts_keep_their_found_set() {
    let (mut h, [inv, _, cl, il]) = cascade_host();
    h.db.layouts.iter_mut().for_each(|l| l.objects.clear());
    let cid = h.db.relationships.last().unwrap().predicates[0].right_field;
    let r = h.db.new_record(inv).unwrap();
    h.db.set_values(inv, r, &[(cid, "2".into())]);
    h.win = Window::new(&h.db, il);
    let steps = vec![
        plain(id::OMIT_RECORD),
        to_record(&h, "2"),
        to_layout(cl),
        var_c(
            &h,
            "$a",
            "Get ( FoundCount ) & \"/\" & Get ( RecordNumber )",
        ),
        to_layout(il),
        exit_c(
            &h,
            "$a & \"|\" & Get ( FoundCount ) & \"/\" & Get ( RecordNumber )",
        ),
    ];
    let (_, o) = go(&mut h, steps);
    assert_eq!(o.result.to_text(), "2/1|2/2");
    assert_eq!(*h.win.found, [1, 2]);
    // The People list shows what the People form found.
    let mut h = TestHost::new(PEOPLE);
    go(
        &mut h,
        vec![to_layout(2), to_layout(1), find("Paris"), to_layout(2)],
    );
    assert_eq!(h.names(), ["Ann", "Dee"]);
}

/// Layouts LA (1) and LA2 (2) on occurrence People, LB (3) and LC (4) on
/// two others of the same table.
fn occurrences_host() -> TestHost {
    let mut h = TestHost::new(PEOPLE);
    for (l, to) in [(3, T + 1), (4, T + 2)] {
        let mut o = h.db.occurrences[0].clone();
        (o.id, o.name) = (to, format!("People {l}"));
        h.db.occurrences.push(o);
        let mut x = h.db.layouts[0].clone();
        (x.id, x.name, x.table_occurrence) = (l, format!("L{l}"), 0x104000 | u64::from(to));
        h.db.layouts.push(x);
    }
    h
}

/// FileMaker 26 (facts M): `Get ( RecordOpenState )` / `Get (
/// RecordOpenCount )` around a transaction, after each step.
#[test]
fn open_records_in_a_transaction() {
    let open = || rawp(sid::OPEN_TRANSACTION, &[], 0, 0);
    let end = || rawp(sid::COMMIT_TRANSACTION, &[], 0, 0);
    let window = rawp(
        sid::NEW_WINDOW,
        &[calc(&occurrences_host(), "\"W2\"")],
        0x4002,
        1,
    );
    let edit = |v: &str| set_field(NAME, v);
    let at = |n: &str| to_record(&occurrences_host(), n);
    let commit = || plain(id::COMMIT);
    let find_mode = || find_step(id::ENTER_FIND_MODE, vec![]);
    let perform = || {
        let mut s = find_step(id::PERFORM_FIND, vec![]);
        if let StepParams::Find { restore, .. } = &mut s.params {
            *restore = false;
        }
        s
    };
    let browse = || step(id::ENTER_BROWSE_MODE, StepParams::Mode { pause: false });
    let city = |v: &str| set_field(CITY, v);
    let rows: Vec<Vec<(Step, &str)>> = vec![
        vec![(edit("\"a\""), "2/1"), (open(), "0/0")],
        vec![(rawp(sid::OPEN_RECORD, &[], 0, 0), "2/1")],
        vec![
            (open(), "0/0"),
            (edit("\"a\""), "2/1"),
            (commit(), "2/1"),
            (at("2"), "0/1"),
            (edit("\"b\""), "2/2"),
            (edit("\"c\""), "2/2"),
            (at("1"), "2/2"),
            // The same record on another occurrence's layout.
            (to_layout(3), "2/2"),
            (to_layout(1), "2/2"),
            // Its edit was committed in the block: nothing to undo.
            (plain(id::REVERT_RECORD), "2/2"),
            (plain(id::NEW_RECORD), "1/3"),
            (commit(), "1/3"),
            (at("2"), "2/3"),
            (at("5"), "1/3"),
            (at("3"), "0/3"),
            (delete(id::DELETE_RECORD), "0/4"),
            // Each window has its own.
            (window, "0/0"),
            (rawp(sid::CLOSE_WINDOW, &[], 0, 0), "0/4"),
            (end(), "0/0"),
        ],
        // A find counts, nothing edited, also when it finds nothing.
        vec![
            (open(), "0/0"),
            (find_mode(), "1/1"),
            (city("\"Paris\""), "1/1"),
            (perform(), "0/1"),
            (find_mode(), "1/2"),
            (city("\"Nowhere\""), "1/2"),
            (perform(), "0/2"),
            (find_mode(), "1/3"),
            (browse(), "0/3"),
            (plain(id::SHOW_ALL), "0/3"),
            (end(), "0/0"),
        ],
        // An empty found set.
        vec![
            (find("Nowhere"), "0/0"),
            (open(), "0/0"),
            (plain(id::NEW_RECORD), "1/1"),
            (rawp(sid::REVERT_TRANSACTION, &[], 0, 0), ""),
            (end(), "0/0"),
        ],
        // Another occurrence's layout, no transaction.
        vec![(edit("\"a\""), "2/1"), (to_layout(3), "0/0")],
    ];
    for (n, row) in rows.into_iter().enumerate() {
        let mut h = occurrences_host();
        let seen = "$$l & Get ( RecordOpenState ) & \"/\" & Get ( RecordOpenCount ) & \" \"";
        let mut steps = Vec::new();
        let mut want = String::new();
        for (s, state) in row {
            steps.push(s);
            if !state.is_empty() {
                steps.push(var_c(&h, "$$l", seen));
                want += &format!("{state} ");
            }
        }
        steps.push(exit_c(&h, "$$l"));
        let (_, o) = go(&mut h, steps);
        assert_eq!(o.result.to_text(), want, "{n}");
    }
}

/// FileMaker 26 (facts L, S).
#[test]
fn found_sets_of_the_occurrences_of_a_table() {
    let host = occurrences_host;
    let sort = |to: u32| {
        let f = FieldRef {
            to,
            field: NAME,
            repetition: 1,
        };
        step(
            id::SORT,
            StepParams::Sort {
                dialog: false,
                restore: true,
                keys: vec![(f, SortOrder::Descending).into()],
            },
        )
    };
    let find = |to: u32| {
        let mut s = find("Paris");
        if let StepParams::Find { requests, .. } = &mut s.params {
            for r in requests.iter_mut() {
                r.criteria.iter_mut().for_each(|c| c.0.to = to);
            }
        }
        s
    };
    let window = |h: &TestHost| rawp(sid::NEW_WINDOW, &[calc(h, "\"W2\"")], 0x4002, 1);
    let close = || rawp(sid::CLOSE_WINDOW, &[], 0, 0);
    let (new, copy) = (|| plain(id::NEW_RECORD), || plain(id::DUPLICATE_RECORD));
    let (all, omit) = (|| plain(id::SHOW_ALL), || plain(id::OMIT_RECORD));
    let (a, b) = (T, T + 1);
    let third = to_record(&host(), "3");
    let go_to = to_layout;
    // Steps; then the set shown, the current position and the sort state.
    type Row = (&'static str, Vec<Step>, &'static [usize], usize, bool);
    let rows: Vec<Row> = vec![
        (
            "LB after a find on LA",
            vec![find(a), go_to(3)],
            &[0, 1, 2, 3],
            0,
            false,
        ),
        (
            "LA2 after it",
            vec![find(a), go_to(3), go_to(2)],
            &[0, 3],
            0,
            false,
        ),
        (
            "LC after a sort on LA",
            vec![sort(a), go_to(4)],
            &[0, 1, 2, 3],
            0,
            false,
        ),
        (
            "new, LB shows all",
            vec![go_to(3), third.clone(), go_to(1), new(), go_to(3)],
            &[0, 1, 2, 3, 4],
            2,
            false,
        ),
        (
            "new, LB shows all, sorted",
            vec![go_to(3), sort(b), go_to(1), new(), go_to(3)],
            &[3, 2, 1, 0, 4],
            3,
            true,
        ),
        (
            "new, LB a find",
            vec![go_to(3), find(b), go_to(1), new(), go_to(3)],
            &[0, 3],
            0,
            false,
        ),
        (
            "new, LB a sorted find",
            vec![go_to(3), find(b), sort(b), go_to(1), new(), go_to(3)],
            &[3, 0],
            1,
            true,
        ),
        (
            "new, LB all but one",
            vec![go_to(3), omit(), go_to(1), new(), go_to(3)],
            &[1, 2, 3],
            0,
            false,
        ),
        (
            "new, LB empty",
            vec![
                go_to(3),
                omit(),
                omit(),
                omit(),
                omit(),
                go_to(1),
                new(),
                go_to(3),
            ],
            &[],
            0,
            false,
        ),
        (
            "copy, LB shows all",
            vec![go_to(3), go_to(1), copy(), go_to(3)],
            &[0, 1, 2, 3, 4],
            0,
            false,
        ),
        (
            "delete on LA",
            vec![go_to(3), go_to(1), delete(id::DELETE_RECORD), go_to(3)],
            &[0, 1, 2],
            0,
            false,
        ),
        (
            "new in W2, W1 shows all",
            vec![window(&host()), new(), close()],
            &[0, 1, 2, 3, 4],
            0,
            false,
        ),
        (
            "new in W2, W1 sorted",
            vec![sort(a), window(&host()), new(), close()],
            &[3, 2, 1, 0, 4],
            3,
            true,
        ),
        (
            "new in W2, W1 a find",
            vec![
                window(&host()),
                all(),
                close(),
                find(a),
                window(&host()),
                new(),
                close(),
            ],
            &[0, 3],
            0,
            false,
        ),
        ("new in a find", vec![find(a), new()], &[0, 3, 4], 2, false),
        (
            "new in a sorted set, committed",
            vec![sort(a), to_record(&host(), "2"), new(), plain(id::COMMIT)],
            &[3, 2, 4, 1, 0],
            2,
            true,
        ),
        (
            "New Window",
            vec![sort(a), to_record(&host(), "2"), window(&host())],
            &[3, 2, 1, 0],
            1,
            true,
        ),
        (
            "a new record reverted",
            vec![
                go_to(3),
                go_to(1),
                new(),
                plain(id::REVERT_RECORD),
                go_to(3),
            ],
            &[0, 1, 2, 3],
            0,
            false,
        ),
    ];
    for (name, steps, found, current, sorted) in rows {
        let mut h = host();
        let (_, o) = go(&mut h, steps);
        assert_eq!(o.last_error, 0, "{name}");
        let w = &h.win;
        assert_eq!(
            (&**w.found, w.current, w.sorted),
            (found, current, sorted),
            "{name}"
        );
    }
}

/// A delete leaves every window's found set, not only the front one's.
#[test]
fn deletes_reach_every_window() {
    let mut h = TestHost::new(PEOPLE);
    let steps = vec![
        to_record(&h, "3"),
        rawp(sid::NEW_WINDOW, &[calc(&h, "\"W2\"")], 0x4002, 1),
        to_record(&h, "1"),
        delete(id::DELETE_RECORD),
        rawp(sid::CLOSE_WINDOW, &[], 0, 0),
        set_field(AGE, "99"),
    ];
    let (_, o) = go(&mut h, steps);
    assert_eq!(o.last_error, 0);
    assert_eq!(h.names(), ["Bob", "Cid", "Dee"]);
    // Cid is still the first window's current record.
    assert_eq!(h.db.tables[0].records[1].values[&AGE], "99");
}

/// A revert gives the layout the block was opened on its records back, not
/// the layout now shown; the record current after the deletion stays so.
#[test]
fn revert_on_another_layout() {
    let (mut h, [inv, _, cl, il]) = cascade_host();
    h.win = Window::new(&h.db, il);
    h.db.new_record(inv).unwrap();
    h.win.found = vec![0, 1, 2].into();
    h.win.current = 2;
    let steps = vec![
        rawp(sid::OPEN_TRANSACTION, &[], 0, 0),
        delete(id::DELETE_RECORD),
        to_layout(cl),
        to_record(&h, "2"),
        rawp(sid::REVERT_TRANSACTION, &[], 0, 0),
        rawp(sid::COMMIT_TRANSACTION, &[], 0, 0),
        var_c(
            &h,
            "$a",
            "Get ( FoundCount ) & \"/\" & Get ( RecordNumber )",
        ),
        to_layout(il),
        exit_c(
            &h,
            "$a & \"|\" & Get ( FoundCount ) & \"/\" & Get ( RecordNumber )",
        ),
    ];
    let (_, o) = go(&mut h, steps);
    assert_eq!(o.result.to_text(), "2/2|3/2");
    assert_eq!(count(&h, inv), 3);
}

/// Set Field on a related record keeps the record it is reached from open:
/// both are checked and counted at the commit, both go back on Revert.
#[test]
fn related_set_field_keeps_the_record_open() {
    let (mut h, [inv, ito, ..]) = cascade_host();
    let (cto, ct) = {
        let (to, t) = layout_table(&h.db, h.win.layout).unwrap();
        (to, t.id)
    };
    let name = h.db.table(ct).unwrap().field_by_name("Name").unwrap().id;
    let cname = h.db.table(inv).unwrap();
    let cname = cname.field_by_name("ClientName").unwrap().id;
    let mods = |h: &TestHost, t: u32| h.db.table(t).unwrap().records[0].modifications;
    let (c0, i0) = (mods(&h, ct), mods(&h, inv));
    let both = || vec![set(cto, name, "\"P\""), set(ito, cname, "\"R\"")];
    let mut s = both();
    s.push(plain(id::REVERT_RECORD));
    go(&mut h, s);
    let v = |h: &TestHost, t: u32, f: u32| h.db.value(t, 0, f).to_text();
    assert_eq!(v(&h, ct, name), "Ada");
    assert_ne!(v(&h, inv, cname), "R");
    let mut s = both();
    s.push(plain(id::COMMIT));
    let (e, _) = go(&mut h, s);
    assert!(e.open.is_empty());
    assert_eq!(
        (v(&h, ct, name), v(&h, inv, cname)),
        ("P".into(), "R".into())
    );
    assert_eq!((mods(&h, ct), mods(&h, inv)), (c0 + 1, i0 + 1));
    // The first record's « not empty » is checked although the related
    // one was written last.
    let t = h.db.tables.iter_mut().find(|t| t.id == ct).unwrap();
    let f = t.fields.iter_mut().find(|f| f.id == name).unwrap();
    f.def.options.resize(26, 0);
    f.def.options[15] |= 1 << 3;
    let s = vec![
        set(cto, name, "\"\""),
        set(ito, cname, "\"S\""),
        plain(id::COMMIT),
    ];
    let (_, o) = go(&mut h, s);
    assert_eq!(o.last_error, 509);
}

/// Records a run left open are committed once the app goes to another
/// record: a later Revert Record gives back only what its own run changed.
#[test]
fn revert_leaves_what_an_earlier_run_changed() {
    let mut h = TestHost::new(PEOPLE);
    let mut e = Engine::new(vec![
        script(1, vec![set_field(NAME, "\"New\"")]),
        script(
            2,
            vec![set_field(NAME, "\"Bad\""), plain(id::REVERT_RECORD)],
        ),
    ]);
    let names = |h: &TestHost| [0, 1].map(|r| h.db.value(T, r, NAME).to_text());
    e.perform(&mut h, 1, None);
    h.win.current = 1;
    let o = e.perform(&mut h, 2, None);
    assert_eq!(o.last_error, 0);
    assert_eq!(names(&h), ["New", "Bob"]);
    // Without a move the record is still open: it goes back.
    e.perform(&mut h, 1, None);
    e.perform(&mut h, 2, None);
    assert_eq!(names(&h), ["New", "Bob"]);
}

/// A delete the account may not make, or cancelled, leaves the open record
/// open: Commit Records still validates it, Revert Record undoes it.
#[test]
fn a_refused_delete_keeps_the_record_open() {
    let mut h = TestHost::new(PEOPLE);
    let mut ask = delete(id::DELETE_ALL_RECORDS);
    ask.params = StepParams::Records {
        dialog: true,
        count: None,
    };
    h.answers.push_back(DialogAnswer {
        button: 2,
        inputs: vec![],
    });
    let steps = vec![set_field(NAME, "\"Bad\""), ask, plain(id::REVERT_RECORD)];
    go(&mut h, steps);
    assert_eq!(h.names(), ["Ann", "Bob", "Cid", "Dee"]);
}

/// Revert Transaction gives back the records deleted on another layout; its
/// found set takes them when it was every record, and stays without them
/// when one was omitted.
#[test]
fn revert_a_delete_on_another_layout() {
    // The Invoices layout with a found set of its own, then never shown.
    for seen in [true, false] {
        let (mut h, [inv, _, cl, il]) = cascade_host();
        let mut steps = vec![];
        if seen {
            steps.extend([to_layout(il), plain(id::OMIT_RECORD), to_layout(cl)]);
        }
        steps.extend([
            rawp(sid::OPEN_TRANSACTION, &[], 0, 0),
            to_layout(il),
            delete(id::DELETE_RECORD),
            rawp(sid::REVERT_TRANSACTION, &[], 0, 0),
            rawp(sid::COMMIT_TRANSACTION, &[], 0, 0),
        ]);
        go(&mut h, steps);
        assert_eq!((h.win.layout, count(&h, inv)), (il, 2));
        let want: &[usize] = if seen { &[] } else { &[0, 1] };
        assert_eq!(*h.win.found, *want);
    }
}

/// FND-05 §2.5 (O10, O26): a sort, and an unsort, keep the current record.
#[test]
fn sort_keeps_the_current_record() {
    let mut h = TestHost::new(PEOPLE);
    let sort = step(
        id::SORT,
        StepParams::Sort {
            dialog: false,
            restore: true,
            keys: vec![(field(NAME), SortOrder::Descending).into()],
        },
    );
    let at = "Get ( RecordNumber ) & People::Name";
    let steps = vec![
        to_record(&h, "2"),
        sort,
        var_c(&h, "$a", at),
        plain(id::UNSORT),
        exit_c(&h, &format!("$a & {at}")),
    ];
    let (_, o) = go(&mut h, steps);
    assert_eq!(o.result.to_text(), "3Bob2Bob");
}

/// SCR-12 §2.5 (E09, N–Q): after Commit Records no field is active; the
/// editing steps give 3 and change nothing.
#[test]
fn commit_leaves_the_field() {
    let mut h = TestHost::new(PEOPLE);
    let steps = vec![
        step(
            id::GO_TO_FIELD,
            StepParams::GoToField {
                field: Some(field(NAME)),
                select: true,
            },
        ),
        plain(id::COMMIT),
        rawp(sid::CLEAR, &[], 0x1000, 0),
        var_c(&h, "$a", "Get ( LastError )"),
        rawp(sid::SELECT_ALL, &[], 0, 0),
        exit_c(&h, "$a & \"/\" & Get ( LastError )"),
    ];
    let (_, o) = go(&mut h, steps);
    assert_eq!(o.result.to_text(), "3/3");
    assert_eq!(h.names(), ["Ann", "Bob", "Cid", "Dee"]);
}

/// Enter Find Mode's stored requests are on the layout's occurrence, whose
/// id need not be its table's.
#[test]
fn stored_requests_on_a_second_occurrence() {
    let mut h = TestHost::new(PEOPLE);
    let to = T + 9;
    h.db.occurrences[0].id = to;
    for l in &mut h.db.layouts {
        l.table_occurrence = 0x104000 | to as u64;
    }
    let mut r = request(false, &[(NAME, "Ann")]);
    r.criteria[0].0.to = to;
    go(
        &mut h,
        vec![
            find_step(id::ENTER_FIND_MODE, vec![r]),
            set(to, NAME, "\"Bob\""),
        ],
    );
    assert_eq!(h.win.requests.len(), 1);
    assert_eq!(h.win.requests[0].criteria, [(NAME, "Bob".to_string())]);
}

/// Set Field in Find mode on a related field adds its criterion.
#[test]
fn set_field_finds_on_a_related_field() {
    let (mut h, [inv, ito, ..]) = cascade_host();
    let cid = h.db.relationships.last().unwrap().predicates[0].right_field;
    assert_eq!(count(&h, inv), 2);
    let steps = vec![
        find_step(id::ENTER_FIND_MODE, vec![]),
        set(ito, cid, "1"),
        step(
            id::PERFORM_FIND,
            StepParams::Find {
                pause: false,
                restore: false,
                requests: vec![],
            },
        ),
    ];
    let (_, o) = go(&mut h, steps);
    // Only client 1 has invoices.
    assert_eq!((o.last_error, h.win.found.as_slice()), (0, &[0][..]));
}

/// FND-05 O23: a sorted found set omitted to nothing, or a find that
/// finds nothing, is unsorted.
#[test]
fn an_empty_found_set_is_unsorted() {
    let none = find("Lima");
    let mut all = plain(id::OMIT_MULTIPLE);
    let h = TestHost::new(PEOPLE);
    all.params = StepParams::Records {
        dialog: false,
        count: Some(calc(&h, "4")),
    };
    for s in [none, all] {
        let mut h = TestHost::new(PEOPLE);
        h.win.sorted = true;
        h.win.sort = SortedBy::all(T, &[SortKey::new(T, NAME, SortOrder::Ascending)]);
        go(&mut h, vec![s]);
        assert!(h.win.found.is_empty() && !h.win.sorted);
    }
}

/// Replace Field Contents in Find mode: no record, nothing replaced.
#[test]
fn replace_in_find_mode() {
    let mut h = TestHost::new(PEOPLE);
    let mut replace = raw_step(
        id::REPLACE_FIELD_CONTENTS,
        T,
        NAME,
        &[calc(&h, "Upper ( People::Name )")],
        0,
    );
    set_byte(&mut replace, 1, 3);
    let (_, o) = go(
        &mut h,
        vec![find_step(id::ENTER_FIND_MODE, vec![]), replace],
    );
    assert_eq!(o.last_error, error::RECORD_MISSING);
    assert_eq!(h.names(), ["Ann", "Bob", "Cid", "Dee"]);
}

/// SCR-11 N04, N05: a layout number given as text.
#[test]
fn layout_number_from_text() {
    for (n, want) in [("\"2x\"", (2, 0)), ("1.7", (1, 105)), ("\"\"", (1, 105))] {
        let mut h = TestHost::new(PEOPLE);
        let s = step(
            id::GO_TO_LAYOUT,
            StepParams::GoToLayout {
                dest: LayoutDest::NumberByCalc(calc(&h, n)),
                animation: Default::default(),
            },
        );
        let (_, o) = go(&mut h, vec![s]);
        assert_eq!((h.win.layout, o.last_error), want, "{n}");
    }
}

/// FND-04 §2.8 (M07): once a sort key of a record of the sorted set is
/// changed, `Get ( SortState )` is 2, until the next sort; another field, a
/// new record, or a key of an unsorted set leaves it.
#[test]
fn a_changed_sort_key_leaves_the_set_partly_sorted() {
    let mut h = TestHost::new(PEOPLE);
    let sort = step(
        id::SORT,
        StepParams::Sort {
            dialog: false,
            restore: true,
            keys: vec![(field(NAME), SortOrder::Ascending).into()],
        },
    );
    let state = |h: &TestHost, n: &str| var_c(h, n, "Get ( SortState )");
    let steps = vec![
        set_field(NAME, "\"Zed\""),
        plain(id::COMMIT),
        state(&h, "$a"),
        sort.clone(),
        state(&h, "$b"),
        set_field(CITY, "\"Nice\""),
        plain(id::COMMIT),
        state(&h, "$c"),
        set_field(NAME, "\"Yan\""),
        plain(id::COMMIT),
        state(&h, "$d"),
        sort.clone(),
        plain(id::NEW_RECORD),
        set_field(NAME, "\"Abe\""),
        plain(id::COMMIT),
        exit_c(&h, "$a & $b & $c & $d & Get ( SortState )"),
    ];
    let (_, o) = go(&mut h, steps);
    assert_eq!(o.result.to_text(), "01121");
}

/// Invoices sorted by related and own fields: of Clients Ada and Bob,
/// each linked to the one before it (`Peer`, a self-join). Returns the
/// host and the ids of (invoices' occurrence, Clients', `Peer`, ClientId,
/// Note, Amt, Clients::Name).
fn sorted_host() -> (TestHost, [u32; 7]) {
    use fmp12::schema::{DataType, SummaryOp};
    use fmp12::schema_edit::{FieldSpec, RelationshipSpec, new_file};
    let mut file = fmp12::File::from_bytes(new_file("Clients").unwrap()).unwrap();
    let mut db = Database::load(&file).unwrap();
    let c = db.tables[0].id;
    let i = db.add_table(&mut file, "Invoices").unwrap();
    let mut add = |t, n: &str, of| db.add_field(&mut file, t, &FieldSpec::new(n, of)).unwrap();
    let (text, number) = (DataType::Text, DataType::Number);
    let (id, name) = (add(c, "Id", number), add(c, "Name", text));
    let (cid, note) = (add(i, "ClientId", number), add(i, "Note", text));
    let (amt, nr, before) = (
        add(i, "Amt", number),
        add(i, "Nr", number),
        add(i, "Before", number),
    );
    let sum = FieldSpec::summary("Sum", SummaryOp::Total, amt);
    db.add_field(&mut file, i, &sum).unwrap();
    let mut part = FieldSpec::calculated("Part", number, "GetSummary ( Sum ; Note )");
    if let fmp12::schema_edit::FieldType::Calculated { stored, .. } = &mut part.field_type {
        *stored = false;
    }
    let part = db.add_field(&mut file, i, &part).unwrap();
    let to = |db: &Database, n: &str| db.occurrences.iter().find(|o| o.name == n).unwrap().id;
    let (cto, ito) = (to(&db, "Clients"), to(&db, "Invoices"));
    let peer = db.add_occurrence(&mut file, i, "Peer").unwrap();
    for (f, other, g) in [(cid, cto, id), (before, peer, nr)] {
        let rel = RelationshipSpec::equal(ito, f, other, g);
        db.add_relationship(&mut file, &rel).unwrap();
    }
    for (k, n) in [("1", "Ada"), ("2", "Bob")] {
        let r = db.new_record(c).unwrap();
        db.set_values(c, r, &[(id, k.into()), (name, n.into())]);
    }
    for (k, (of, n, a)) in [
        ("1", "a", "1"),
        ("2", "a", "2"),
        ("1", "a", "4"),
        ("2", "b", "8"),
    ]
    .into_iter()
    .enumerate()
    {
        let r = db.new_record(i).unwrap();
        let (k, last) = ((k + 1).to_string(), k.to_string());
        let of = [(cid, of.into()), (note, n.into()), (amt, a.into())];
        db.set_values(i, r, &of);
        db.set_values(i, r, &[(nr, k), (before, last)]);
    }
    let l = db
        .layouts
        .iter_mut()
        .find(|l| l.name == "Invoices")
        .unwrap();
    l.objects = vec![fmp12::layouts::LayoutObject {
        id: 1,
        kind: 1,
        field: Some((0x104000 | u64::from(ito), part.into(), 1)),
        ..Default::default()
    }];
    let layout = l.id;
    let h = TestHost {
        win: Window::new(&db, layout),
        db,
        ..TestHost::new(&[])
    };
    (h, [ito, cto, peer, cid, note, amt, name])
}

/// A sort by a related field, then by an own one: GetSummary's groups
/// follow both keys. A sort by a field of a self-join's occurrence is not
/// one by the layout's field of the same number.
#[test]
fn related_sort_keys_part_the_groups() {
    let (_, [ito, cto, peer, _, note, _, name]) = sorted_host();
    for (keys, want) in [
        (vec![(ito, note)], "7"),
        (vec![(cto, name), (ito, note)], "5"),
        (vec![(peer, note)], ""),
        (vec![(peer, note), (ito, note)], "1"),
    ] {
        let (mut h, _) = sorted_host();
        let key = |(to, field)| {
            let of = FieldRef {
                to,
                field,
                repetition: 1,
            };
            (of, SortOrder::Ascending).into()
        };
        let sort = step(
            id::SORT,
            StepParams::Sort {
                dialog: false,
                restore: true,
                keys: keys.iter().copied().map(key).collect(),
            },
        );
        let out = exit_c(&h, "GetSummary ( Invoices::Sum ; Invoices::Note )");
        let (_, o) = go(&mut h, vec![sort, out]);
        assert_eq!(o.result.to_text(), want, "{keys:?}");
        let at: Vec<_> = h.win.sort.iter().map(|k| (k.key.to, k.key.field)).collect();
        assert_eq!(at, keys);
    }
}

/// Sorted by a related field, the order is stale once the match field
/// changes, not with any edit.
#[test]
fn an_edit_of_the_match_field_ends_a_related_sort() {
    let (_, [ito, cto, _, cid, _, amt, name]) = sorted_host();
    for (f, want) in [(amt, "1"), (cid, "2")] {
        let (mut h, _) = sorted_host();
        let of = FieldRef {
            to: cto,
            field: name,
            repetition: 1,
        };
        let sort = step(
            id::SORT,
            StepParams::Sort {
                dialog: false,
                restore: true,
                keys: vec![(of, SortOrder::Ascending).into()],
            },
        );
        let steps = vec![
            sort,
            set(ito, f, "2"),
            plain(id::COMMIT),
            exit_c(&h, "Get ( SortState )"),
        ];
        let (_, o) = go(&mut h, steps);
        assert_eq!(o.result.to_text(), want, "{f}");
    }
}

/// Execute FileMaker Data API: the request's sort is the one its summaries
/// see.
#[test]
fn a_data_api_read_sums_by_its_sort() {
    let (mut h, _) = sorted_host();
    let req = r#"{"layouts":"Invoices","sort":[{"fieldName":"Note"}]}"#;
    let mut e = Engine::new(Vec::new());
    let (code, out, _) = crate::net::dataapi::execute(&mut e, &mut h, "Clients", req);
    assert_eq!(code, 0, "{out}");
    let j: serde_json::Value = serde_json::from_str(&out).unwrap();
    let rows = j["response"]["data"].as_array().unwrap().iter();
    let parts: Vec<String> = rows.map(|r| r["fieldData"]["Part"].to_string()).collect();
    assert_eq!(parts, ["7", "7", "7", "8"]);
}
