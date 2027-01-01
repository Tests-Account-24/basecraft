//! `==` with wildcards, as FileMaker Pro 26.0.1 on a Mac answers it.

#![allow(clippy::unwrap_used)]

use fmfind::{FieldType, Language, MemTable, Request, Scope, find};

/// The `values`, one a record, that `criterion` finds.
fn found<'a>(criterion: &str, values: &[&'a str]) -> Vec<&'a str> {
    let mut t = MemTable::new(fmlocale::fr_fr());
    t.add_field("f", FieldType::Text, Language::Default);
    for (id, v) in (0..).zip(values) {
        t.add_record(id, &[("f", v)]);
    }
    let request = Request {
        omit: false,
        criteria: vec![("f".into(), criterion.into())],
    };
    let ids = find(&t, &[request], Scope::New, 1).unwrap_or_default();
    ids.iter().map(|&id| values[id as usize]).collect()
}

/// `*` and `@` stand for any sign, a space and a line break too.
#[test]
fn wildcards_stand_for_signs() {
    let values = [
        "mousetrap",
        "mouse-trap",
        "mouse trap",
        "mouse/trap",
        "mouse\rtrap",
        "mouse.trap",
        "mouse@trap",
        "mouse--trap",
        "mousextrap",
        "a mouse-trap",
        "mouse5trap",
    ];
    assert_eq!(
        found("==mouse@trap", &values),
        [
            "mouse-trap",
            "mouse trap",
            "mouse/trap",
            "mouse\rtrap",
            "mouse.trap",
            "mouse@trap",
            "mousextrap",
            "mouse5trap",
        ]
    );
    let all: Vec<_> = (values.iter().copied())
        .filter(|v| !v.starts_with("a "))
        .collect();
    assert_eq!(found("==mouse*trap", &values), all);
    assert_eq!(found("==mouse#trap", &values), ["mouse5trap"]);
}

#[test]
fn mail_addresses() {
    let values = [
        "ann@site.com",
        "ann.lee@site.com",
        "Ann Lee <ann3@site.com>",
        "ann@site.co.uk",
    ];
    for v in values {
        assert_eq!(found(&format!("=={v}"), &values), [v]);
    }
}
