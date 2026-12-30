//! What the record engine does behind a dialog of the application.

#![allow(clippy::unwrap_used)]

use egui_kittest::kittest::Queryable;

/// Records › Replace Field Contents by calculation sees the window's found
/// set, in its order (CAL-17 §2.8).
#[test]
fn a_replace_by_calculation_sees_the_found_set() {
    crate::i18n::set_french(Some(false));
    let mut app = crate::ui_tests::shop_app();
    let (o, t) = (app.occ().unwrap(), app.table().unwrap());
    let d = app.doc.as_mut().unwrap();
    let mut objects = d.layouts[app.layout].objects.iter();
    let f = objects.find_map(|o| o.field).unwrap().1 as u32;
    let db = &mut d.db;
    while db.table(t).unwrap().records.len() < 4 {
        db.new_record(t).unwrap();
    }
    db.set_values(t, 0, &[(f, "9".into())]);
    *app.found(o) = vec![3, 1];
    let mut h = crate::ui_tests::harness_for(app);
    h.run_steps(3);
    h.state_mut().open_replace_contents();
    h.run_steps(3);
    let st = h.state_mut().m8.replace.as_mut().unwrap();
    (st.kind, st.calc) = (2, "Get ( RecordNumber )".into());
    h.run_steps(2);
    h.get_by_label("Replace").click();
    h.run_steps(3);
    let db = &h.state().doc.as_ref().unwrap().db;
    let v = |r| db.value(t, r, f).to_text();
    assert_eq!([v(3), v(1), v(0)], ["1", "2", "9"]);
}
