//! CAL-21 and CAL-34 outside a script: the front window as last drawn
//! ([`crate::FrontWindow`]) answers a layout calculation's
//! GetLayoutObjectAttribute and the active field's `Get` flags.

use super::steps::{exit_c, go};
use super::*;

#[test]
fn layout_calculations_see_the_front_window() {
    let mut h = TestHost::new(PEOPLE);
    h.db.layouts[0].objects = vec![fmp12::layouts::LayoutObject {
        id: 1,
        kind: 1,
        field: Some((T as u64, NAME as u64, 1)),
        name: "fn".into(),
        bounds: fmp12::layouts::Bounds {
            top: 10.0,
            left: 20.0,
            bottom: 30.0,
            right: 120.0,
        },
        ..Default::default()
    }];
    let src = "GetLayoutObjectAttribute ( \"fn\" ; \"objectType\" ) & \"|\" & \
               GetLayoutObjectAttribute ( \"fn\" ; \"width\" ) & \"|\" & \
               Get ( ActiveFieldName ) & \"|\" & Get ( ActiveLayoutObjectName ) & \"|\" & \
               Get ( ActiveRepetitionNumber ) & \"|\" & Get ( ActiveSelectionStart )";
    let r = h.win.found[0];
    // No front window: the calculation engine's defaults (empty).
    assert_eq!(h.db.eval_source(src, T, 0, Some(r)).to_text(), "|||||");
    // The user is in the field, its insertion point after "An".
    let mut w = h.win.clone();
    w.field = Some(FieldRef {
        to: T,
        field: NAME,
        repetition: 1,
    });
    w.object = "fn".into();
    w.selection = (2, 0);
    h.db.windows.front = engine::Front(Some(std::sync::Arc::new(crate::FrontWindow(w))));
    assert_eq!(
        h.db.eval_source(src, T, 0, Some(r)).to_text(),
        "field|100|Name|fn|1|3"
    );
    // CAL-34 §2.1: the field's text as shown.
    let c =
        h.db.eval_source("Get ( ActiveFieldContents )", T, 0, Some(r));
    assert_eq!(c.to_text(), "Ann");
    // CAL-21 v1.2 §2.4.1: `name` is empty for a named object too, and
    // GetLayoutObjectOwnerInfo given a name is the "not found" JSON.
    let n = h.db.eval_source(
        "GetLayoutObjectAttribute ( \"fn\" ; \"name\" ) & \"|\" & GetLayoutObjectOwnerInfo ( \"fn\" )",
        T,
        0,
        Some(r),
    );
    let n = n.to_text();
    assert!(n.starts_with("|{"), "{n}");
    assert!(n.contains("\"Index\" : 4294967295"), "{n}");
}

/// CAL-32 §2.2 (G13): WindowUUID is 32 upper-case hexadecimal digits, the
/// same on each call for a window, another for another window; the
/// desktop size is the screen's; AllowFormattingBarState is 1.
#[test]
fn window_uuid_desktop_and_formatting_bar() {
    let mut h = TestHost::new(PEOPLE);
    h.win.host.screen = Some((1800.0, 1130.0));
    let get = |h: &mut TestHost, f: &str| {
        let c = super::steps::calc(h, &format!("Get ( {f} )"));
        Engine::new(Vec::new()).evaluate(h, &c).unwrap().to_text()
    };
    let u = get(&mut h, "WindowUUID");
    assert_eq!(u.len(), 32);
    assert!(
        u.chars()
            .all(|c| c.is_ascii_digit() || ('A'..='F').contains(&c))
    );
    assert_eq!(get(&mut h, "WindowUUID"), u);
    h.win.id = 1;
    assert_ne!(get(&mut h, "WindowUUID"), u);
    assert_eq!(get(&mut h, "WindowDesktopWidth"), "1800");
    assert_eq!(get(&mut h, "WindowDesktopHeight"), "1130");
    assert_eq!(get(&mut h, "AllowFormattingBarState"), "1");
}

/// REC-06 N12, CAL-20 §2.1: the file named by `Get ( FileName )` is the
/// current one for every design function, `RelationInfo` gives its name.
#[test]
fn design_functions_take_the_files_own_name() {
    const SN: u32 = 20;
    let mut h = TestHost::new(PEOPLE);
    h.win.host.file_name = "Été".into();
    let serial = fmstore::options::Options::PLAIN.with_serial_on_create(true);
    let mut f = rec07::field_def(SN, "sN", 1, 1, serial);
    f.def.serial_next = "5".into();
    h.db.tables[0].fields.push(f);
    let other = fmp12::graph::TableOccurrence {
        id: T + 1,
        name: "Friends".into(),
        base_table: T,
        ..Default::default()
    };
    h.db.occurrences.push(other);
    h.db.relationships.push(fmp12::graph::Relationship {
        id: 1,
        left: T,
        right: T + 1,
        predicates: vec![fmp12::graph::Predicate {
            op: fmp12::graph::JoinOp::Equal,
            left_field: CITY,
            right_field: CITY,
        }],
        ..Default::default()
    });
    h.db.layouts[0].objects = vec![fmp12::layouts::LayoutObject {
        id: 1,
        kind: 1,
        name: "n".into(),
        field: Some((0x10_4000 | T as u64, NAME as u64, 1)),
        ..Default::default()
    }];
    for (src, want) in [
        ("GetNextSerialValue ( Get ( FileName ) ; \"sN\" )", "5"),
        ("GetNextSerialValue ( \"éTé\" ; \"People::sN\" )", "5"),
        ("GetNextSerialValue ( \"Other\" ; \"sN\" )", ""),
        ("LayoutObjectNames ( Get ( FileName ) ; \"People\" )", "n"),
        (
            "RelationInfo ( Get ( FileName ) ; \"Friends\" )",
            "Source:Été\rTable:People\rOptions:\rPeople::City = Friends::City",
        ),
    ] {
        let steps = vec![exit_c(&h, src)];
        let (_, o) = go(&mut h, steps);
        assert_eq!(o.result.to_text(), want, "{src}");
    }
}
