//! The error codes of steps, each through a script run.

use super::steps::{calc, go, var_c};
use super::*;
use crate::steps::sid;
use fmp12::security::{NO_ACCESS, RecordAccess, TableAccess};

/// SCR-03 §2.5 (H03): Set Variable stores `?` for a value that fails to
/// evaluate, with error 0.
#[test]
fn set_variable_of_a_failed_evaluation() {
    for src in ["Evaluate ( \"1+\" )", "GetField ( \"zz\" )", "1/0"] {
        let mut h = TestHost::new(PEOPLE);
        let step = var_c(&h, "$$a", src);
        let (e, o) = go(&mut h, vec![step]);
        let v = e.session.globals.get(&("$$a".into(), 1));
        assert_eq!(v.map(|v| v.to_text()).as_deref(), Some("?"), "{src}");
        assert_eq!(o.last_error, 0, "{src}");
    }
}

/// FileMaker 26: sorting by a field of no access is 204; the found set
/// keeps its order.
#[test]
fn sort_by_a_field_of_no_access() {
    let sort = |f| {
        let keys = vec![fmp12::graph::SortKey::new(T, f, SortOrder::Descending)];
        let params = StepParams::Sort {
            dialog: false,
            restore: true,
            keys,
        };
        step(id::SORT, params)
    };
    for (f, code) in [(CITY, 204), (AGE, 0)] {
        for step in [sort(f), raw_step(sid::SORT_BY_FIELD, T, f, &[], 0)] {
            let mut h = TestHost::new(PEOPLE);
            let mut t = TableAccess {
                access: RecordAccess::ALL,
                ..Default::default()
            };
            t.fields.insert(CITY, NO_ACCESS);
            h.db.access = super::privileges::access(|s| {
                s.tables.insert(T, t);
            });
            h.win.found = vec![3, 0, 1, 2].into();
            let (_, o) = go(&mut h, vec![step]);
            assert_eq!(o.last_error, code, "{f}");
            assert_eq!(h.win.found[..] == [3, 0, 1, 2], code == 204, "{f}");
        }
    }
    // REC-07 §2.4: only errors of steps that change data revert; a sort's
    // keeps the transaction and its records.
    let mut h = TestHost::new(PEOPLE);
    let mut t = TableAccess {
        access: RecordAccess::ALL,
        ..Default::default()
    };
    t.fields.insert(CITY, NO_ACCESS);
    h.db.access = super::privileges::access(|s| {
        s.tables.insert(T, t);
    });
    let n = h.db.tables[0].records.len();
    let steps = vec![
        raw_step(sid::OPEN_TRANSACTION, T, 0, &[], 0),
        plain(id::NEW_RECORD),
        set_field(NAME, "\"Zed\""),
        sort(CITY),
        var_c(&h, "$$e", "Get ( LastError )"),
        raw_step(sid::COMMIT_TRANSACTION, T, 0, &[], 0),
    ];
    let (e, _) = go(&mut h, steps);
    assert_eq!(e.session.globals[&("$$e".into(), 1)].to_text(), "204");
    assert_eq!(h.db.tables[0].records.len(), n + 1);
}

/// SCR-05: a calculation field can't be modified, 201; Replace Field
/// Contents in each of its modes.
#[test]
fn replace_in_a_calculation_field() {
    for with in [1, 2, 3] {
        let mut h = TestHost::new(PEOPLE);
        let f = h.db.tables[0].fields.iter_mut().find(|f| f.id == CITY);
        f.unwrap().kind = fmp12::schema::FieldKind::Calculated;
        let c = calc(&h, "\"x\"");
        let mut s = raw_step(id::REPLACE_FIELD_CONTENTS, T, CITY, &[c], 0);
        set_byte(&mut s, 1, with);
        let (_, o) = go(&mut h, vec![s]);
        assert_eq!(o.last_error, 201, "{with}");
    }
}

/// SCR-12 v1.2 F03: Paste with an empty clipboard is 3.
#[test]
fn paste_of_an_empty_clipboard() {
    let mut h = TestHost::new(PEOPLE);
    super::steps::with_fields(&mut h);
    let steps = vec![
        set_field(NAME, "\"\""),
        raw_step(sid::COPY, T, NAME, &[], 0x80),
    ];
    let (mut e, _) = go(&mut h, steps);
    assert_eq!(e.clipboard.as_deref(), Some(""));
    let o = e.run_step(&mut h, &raw_step(id::PASTE, T, CITY, &[], 0x80));
    assert_eq!(o.last_error, 3);
}
