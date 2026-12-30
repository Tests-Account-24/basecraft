//! LOC-03 v1.4 §2.1.3: Edit › Spelling › Check Layout… through its menu
//! and dialog. The user dictionary is never written in the tests
//! (`prefs::dir` is `None`).

#![allow(clippy::unwrap_used)]

use egui_kittest::kittest::Queryable;
use fmp12::layouts::{LOCKED, merge_ref_text};
use fmstore::spelling::WordList;
use fmstore::styled::{CharStyle, Styled, mask};

use super::*;
use crate::journey_tests::J;
use crate::spelling_ui::set_main;

/// Text object `id` at `left`–`right`, right-aligned with `end`.
fn text(id: u64, t: &str, left: f64, right: f64, end: bool) -> LayoutObject {
    let mut style = new_style(70);
    if end {
        let v = theme::Value::Enum(3);
        style = theme::with_local_prop(&style, SELF, NORMAL, prop::TEXT_ALIGN, Some(&v));
    }
    let top = 10.0 + 25.0 * (id - 900) as f64;
    LayoutObject {
        id,
        kind: kind::TEXT,
        bounds: Bounds {
            top,
            left,
            bottom: top + 22.0,
            right,
        },
        style_raw: style,
        text: Some(t.into()),
        text_flags: Some(fmstore::layouts::text_flags_for(t)),
        ..Default::default()
    }
}

/// The shop file's layout with `objects` for its text objects, saved, in
/// Layout mode; `words` are the main dictionary.
fn layout_with(objects: Vec<LayoutObject>, words: &str) -> J {
    set_main(Some(WordList::parse(words)));
    let mut app = crate::ui_tests::shop_app();
    let i = app.layout;
    let d = app.doc.as_mut().unwrap();
    d.layouts[i].objects.retain(|o| o.kind != kind::TEXT);
    d.layouts[i].objects.extend(objects);
    d.db.layouts = d.layouts.clone();
    app.enter_layout();
    let mut j = J {
        h: crate::ui_tests::harness_for(app),
        gaps: Vec::new(),
        tmp: Vec::new(),
    };
    j.run(2);
    j
}

fn ds(j: &J) -> &Designer {
    j.app().designer.as_ref().unwrap()
}

fn shown(j: &J, id: u64) -> (String, f64, f64) {
    let o = ds(j).object(id).unwrap();
    (o.text.clone().unwrap(), o.bounds.left, o.bounds.right)
}

fn check_layout(j: &mut J) {
    assert!(j.menu(&["Edit", "Spelling", "Check Layout…"]));
}

/// S17–S22: every occurrence replaced at once, bold kept, the objects
/// stopped on or changed fitted with the edge on their alignment side in
/// place, the others left; closing the dialog as *Annuler* keeps it all;
/// Revert Layout brings it back; *Ignorer tout* lasts for the session.
#[test]
fn replace_in_check_layout() {
    let bold = theme::Value::Enum(2);
    let mut third = text(906, "Bonjjour gras", 390.0, 590.0, false);
    third.style_raw = theme::with_local_prop(
        &third.style_raw,
        SELF,
        NORMAL,
        prop::FONT_WEIGHT,
        Some(&bold),
    );
    let style = third.style_raw.clone();
    let mut j = layout_with(
        vec![
            // Not in the order they were made.
            third,
            text(901, "ClientId", 20.0, 142.0, true),
            text(902, "Montant", 20.0, 142.0, true),
            text(903, "Total", 20.0, 142.0, true),
            text(904, "Bonjjour le monde", 390.0, 590.0, true),
            text(905, "Salut Bonjjour ami", 390.0, 590.0, false),
        ],
        "montant\ntotal\nbonjour\nle\nmonde\nsalut\nami\ngras\n",
    );
    let all = |j: &J| (901..=906).map(|i| shown(j, i)).collect::<Vec<_>>();
    let saved = all(&j);
    let state = |j: &J| {
        let c = j.app().spell.check.as_ref().unwrap();
        let n = (c.walk.words_checked(), c.walk.questionable_count());
        (c.walk.current().map(|q| q.word.clone()), n)
    };
    check_layout(&mut j);
    assert_eq!(state(&j), (Some("ClientId".into()), (1, 1)), "S17");
    let label = shown(&j, 901);
    assert!(label.1 > 20.0 && label.2 == 142.0, "fitted: {label:?}");
    assert!(j.click("Skip"));
    assert_eq!(state(&j), (Some("Bonjjour".into()), (4, 2)), "S18");
    let one = shown(&j, 904);
    assert!(one.1 > 390.0 && one.2 == 590.0, "fitted: {one:?}");
    assert!(j.type_into("Word", "Bonjour"));
    assert!(j.click("Replace"));
    assert_eq!(state(&j), (None, (11, 2)), "S19");
    let now = all(&j);
    let texts: Vec<_> = now[3..].iter().map(|t| t.0.as_str()).collect();
    let want = ["Bonjour le monde", "Salut Bonjour ami", "Bonjour gras"];
    assert_eq!(texts, want);
    assert!(now[3].1 > one.1 && now[3].2 == 590.0, "{:?}", now[3]);
    for t in &now[4..] {
        assert!(t.1 == 390.0 && t.2 < 590.0, "{t:?}");
    }
    assert_eq!(now[1..3], saved[1..3], "passed without a stop");
    assert_eq!(ds(&j).object(906).unwrap().style_raw, style);
    // S20: closed without *Fin*.
    assert!(j.click("Close window"));
    assert!(j.app().spell.check.is_none());
    assert_eq!(all(&j), now);
    assert!(ds(&j).changed());
    // BaseCraft's own: one undo step for the whole check.
    let undo = |j: &mut J, redo: bool| {
        let ds = j.h.state_mut().designer.as_mut().unwrap();
        if redo {
            ds.redo()
        } else {
            ds.undo()
        }
        j.run(2);
    };
    undo(&mut j, false);
    assert_eq!(all(&j), saved);
    assert!(!ds(&j).changed());
    undo(&mut j, true);
    assert_eq!(all(&j), now);
    // S21: Layouts › Revert Layout….
    assert!(j.menu(&["Layouts", "Revert Layout…"]));
    assert!(j.click(tr("Yes")));
    assert_eq!(all(&j), saved);
    assert!(!ds(&j).changed());
    // S22: `ClientId` is ignored until the application quits.
    check_layout(&mut j);
    assert_eq!(state(&j).0.as_deref(), Some("Bonjjour"));
    assert_eq!(shown(&j, 901), saved[0]);
    assert!(j.click("Close window"));
    set_main(None);
}

/// Merge fields and symbols are neither checked nor changed, a word in
/// another case is another word, the style runs move with the text, a
/// text in a group resizes the group, a locked one is left with a notice.
#[test]
fn check_layout_leaves_references_and_locked_objects() {
    let name = "<<Élvée>>";
    let field = format!("<<{}>>", merge_ref_text(1, 1, false));
    let first = format!("{field}Élvée {name}{{{{1015}}}} Élvée fin");
    let mut runs = text(901, &first, 20.0, 400.0, false);
    let red = CharStyle::new(mask::COLOR, 0, 0, 12, [255, 0, 0, 255]);
    let plain = CharStyle::plain(12, [0, 0, 0, 255]);
    let at = first.chars().count() - 3;
    let st = Styled {
        chars: vec![(0, plain), (at as u32, red)],
        ..Styled::plain(&first)
    };
    set_styled_text(&mut runs, st);
    let group = LayoutObject {
        kind: kind::GROUP,
        text: None,
        ..text(902, "", 100.0, 300.0, false)
    };
    let mut member = text(903, "Élvée", 0.0, 200.0, false);
    (member.bounds.top, member.bounds.bottom) = (0.0, 22.0);
    member.parent = Some(902);
    let mut locked = text(904, "Élvée", 20.0, 220.0, false);
    locked.options |= LOCKED;
    let other = text(905, "élvée", 20.0, 220.0, false);
    let words = "élevée\nfin\n";
    let mut j = layout_with(vec![runs, group, member, locked, other], words);
    check_layout(&mut j);
    assert!(j.type_into("Word", "Élevée"));
    assert!(j.click("Replace"));
    let c = j.app().spell.check.as_ref().unwrap();
    assert_eq!(c.walk.current().map(|q| q.word.as_str()), Some("élvée"));
    assert_eq!(c.walk.words_checked(), 6, "no reference counted");
    j.h.get_by_label("An object was not changed (locked?).");
    assert_eq!(
        shown(&j, 901).0,
        format!("{field}Élevée {name}{{{{1015}}}} Élevée fin")
    );
    let st = styled_text(ds(&j).object(901).unwrap()).unwrap();
    assert_eq!(st.chars, [(0, plain), (at as u32 + 2, red)]);
    let m = shown(&j, 903);
    assert!(m.0 == "Élevée" && m.1 == 0.0 && m.2 < 200.0, "{m:?}");
    let g = &ds(&j).object(902).unwrap().bounds;
    assert_eq!((g.left, g.right), (100.0, 100.0 + m.2));
    assert_eq!(shown(&j, 904), ("Élvée".into(), 20.0, 220.0));
    assert_eq!(shown(&j, 905).0, "élvée");
    set_main(None);
}

/// Fitting measures each run at its own size and a merge field by its
/// name; a wrapped paragraph keeps its width, a text on one line follows
/// a longer word, a centred one stays centred.
#[test]
fn check_layout_fits() {
    let mut big = text(901, "zqa zqa", 20.0, 400.0, false);
    let st = Styled {
        chars: vec![(0, CharStyle::new(mask::SIZE, 0, 0, 36, [0, 0, 0, 255]))],
        ..Styled::plain("zqa zqa")
    };
    set_styled_text(&mut big, st);
    let wrapping = |id: u64, t: &str, right: f64| LayoutObject {
        text_flags: Some(fmstore::layouts::TEXT_WRAP),
        ..text(id, t, 20.0, right, false)
    };
    let long = "zqa le le le le le le le le le le";
    let centred = theme::Value::Enum(2);
    let mut centre = text(905, "zqa", 100.0, 300.0, false);
    centre.style_raw = theme::with_local_prop(
        &centre.style_raw,
        SELF,
        NORMAL,
        prop::TEXT_ALIGN,
        Some(&centred),
    );
    let mut j = layout_with(
        vec![
            big,
            text(902, "zqa zqa", 20.0, 400.0, false),
            wrapping(903, long, 80.0),
            wrapping(904, "zqa", 50.0),
            centre,
        ],
        "le\n",
    );
    check_layout(&mut j);
    assert!(j.type_into("Word", "lelelelelele"));
    assert!(j.click("Replace"));
    let w = |j: &J, id| {
        let o = shown(j, id);
        o.2 - o.1
    };
    assert!(w(&j, 901) > 2.5 * w(&j, 902), "36 points");
    assert_eq!(w(&j, 903), 60.0);
    assert!(w(&j, 904) > 30.0);
    let c = shown(&j, 905);
    assert!(w(&j, 905) < 200.0 && (c.1 + c.2 - 400.0).abs() <= 1.0);
    set_main(None);
}

/// Characters outside the basic plane before the word, a word twice in one
/// text, nested groups in a portal, and a word replaced by nothing.
#[test]
fn check_layout_odd_texts() {
    let mut two = text(901, "\u{1f600} zqa, zqa fin", 20.0, 400.0, false);
    let red = CharStyle::new(mask::COLOR, 0, 0, 12, [255, 0, 0, 255]);
    let plain = CharStyle::plain(12, [0, 0, 0, 255]);
    let st = Styled {
        chars: vec![(0, plain), (7, red)],
        ..Styled::plain(two.text.as_deref().unwrap())
    };
    set_styled_text(&mut two, st);
    let boxed = |id: u64, kind, parent, left: f64, right: f64| LayoutObject {
        kind,
        text: None,
        parent,
        bounds: Bounds {
            top: 0.0,
            left,
            bottom: 22.0,
            right,
        },
        ..text(id, "", 0.0, 0.0, false)
    };
    let mut inner = text(905, "zqa", 0.0, 200.0, true);
    (inner.bounds.top, inner.bounds.bottom, inner.parent) = (0.0, 22.0, Some(904));
    let mut j = layout_with(
        vec![
            two,
            inner,
            boxed(904, kind::GROUP, Some(903), 0.0, 200.0),
            boxed(903, kind::GROUP, Some(902), 30.0, 230.0),
            boxed(902, kind::PORTAL, None, 100.0, 500.0),
        ],
        "fin\n",
    );
    check_layout(&mut j);
    assert!(j.type_into("Word", "le"));
    assert!(j.click("Replace"));
    assert_eq!(shown(&j, 901).0, "\u{1f600} le, le fin");
    let st = styled_text(ds(&j).object(901).unwrap()).unwrap();
    assert_eq!(st.chars, [(0, plain), (6, red)]);
    // The right edge of the right-aligned text stays at 100 + 30 + 200.
    let abs = |j: &J, id| ds(j).layout.absolute(ds(j).object(id).unwrap());
    let b = abs(&j, 905);
    assert!(b.right == 330.0 && b.left > 280.0, "{b:?}");
    assert_eq!((abs(&j, 904), abs(&j, 903)), (b.clone(), b));
    assert!(j.click("Close window"));
    // Nothing in place of a word.
    let mut d = Designer::new(j.app().doc.as_ref().unwrap(), 0);
    d.layout = ds(&j).layout.clone();
    assert!(d.replace_word(j.app().doc.as_ref().unwrap(), "le", ""));
    let t = |id| d.object(id).unwrap().text.as_deref().unwrap();
    assert_eq!((t(905), t(901)), ("", "\u{1f600} ,  fin"));
    set_main(None);
}
