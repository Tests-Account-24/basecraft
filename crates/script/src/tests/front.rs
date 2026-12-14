//! CAL-21 and CAL-34 outside a script: the front window as last drawn
//! ([`crate::FrontWindow`]) answers a layout calculation's
//! GetLayoutObjectAttribute and the active field's `Get` flags.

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
