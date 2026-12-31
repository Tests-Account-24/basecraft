//! Typing in a field whose text takes several lines: the lines stay where
//! they are drawn, and the pointer and the arrows find them.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use egui::emath::GuiRounding as _;
use egui::{Key, Modifiers as M, Pos2, Rect};
use egui_kittest::Harness;
use fmp12::layouts::LayoutObject;
use fmp12::theme::{NORMAL, SELF, Value, prop, with_local_prop};

use super::*;
use crate::entry_tests::{bills, run, values};
use crate::journey_tests::press;

/// A blank line, a line too long for the field and a last space.
const NOTE: &str =
    "The key is in the shed.\rBeds \r\rDug in early spring, with gloves and a spade.\rEnd";

/// Two bills, the first with `text` in its Nom: a field 120 points wide and
/// `high` points high, changed by `change`.
fn notes(text: &str, high: f64, change: impl Fn(&mut LayoutObject)) -> App {
    let mut app = bills(2, 0, 1);
    let d = app.doc.as_mut().unwrap();
    let l = &mut d.layouts[app.layout];
    l.objects.retain(|o| o.id < 110);
    l.tab_order.retain(|o| *o < 110);
    let o = &mut l.objects[0];
    o.bounds.bottom = o.bounds.top + high;
    change(o);
    let (t, f) = nom(d);
    d.db.set_values(t, 0, &[(f, text.to_string())]);
    app
}

fn nom(d: &Doc) -> (u32, u32) {
    let t = d.db.tables.iter().find(|t| t.name == "Bills").unwrap();
    (t.id, t.field_by_name("Nom").unwrap().id)
}

/// The start of the page, and the notes field on it.
fn places(h: &Harness<'_, App>) -> (Pos2, Rect) {
    let key = egui::Id::NULL.with("bc_browse_origin");
    let origin: Pos2 = h.ctx.data(|d| d.get_temp(key)).unwrap();
    let a = h.state();
    let l = &a.doc.as_ref().unwrap().layouts[a.layout];
    let b = l.absolute(&l.objects[0]);
    let at = |x: f64, y: f64| origin + egui::vec2(x as f32, y as f32);
    (
        origin,
        Rect::from_min_max(at(b.left, b.top), at(b.right, b.bottom)),
    )
}

/// The lines to be seen in the notes field: the words, where they start and
/// their baseline, on whole pixels as they are drawn.
fn drawn(h: &Harness<'_, App>) -> Vec<(String, Pos2)> {
    let (_, b) = places(h);
    let px = h.ctx.pixels_per_point();
    let mut lines = Vec::new();
    for s in &h.output().shapes {
        let egui::Shape::Text(t) = &s.shape else {
            continue;
        };
        let clear = |s: &egui::text::LayoutSection| s.format.color.a() == 0;
        if t.galley.job.sections.iter().all(clear) {
            continue;
        }
        for row in &t.galley.rows {
            let Some(g) = row.glyphs.first() else {
                continue;
            };
            let start = t.pos.round_to_pixels(px) + row.pos.to_vec2();
            let at = start + g.pos.to_vec2().round_to_pixels(px);
            if b.contains(at) && s.clip_rect.contains(at - egui::vec2(-1.0, 1.0)) {
                lines.push((row.text().trim_end().to_string(), at));
            }
        }
    }
    lines.sort_by(|a, b| a.1.y.total_cmp(&b.1.y));
    lines
}

/// A click on the first letter of the line that starts with `words`.
fn click(h: &mut Harness<'_, App>, words: &str) {
    let lines = drawn(h);
    let line = lines.iter().find(|l| l.0.starts_with(words));
    press(h, line.unwrap().1 + egui::vec2(1.0, -3.0));
    h.run_steps(4);
}

/// A click beside the fields: the field is left and the record saved.
fn leave(h: &mut Harness<'_, App>) {
    let (origin, _) = places(h);
    press(h, origin + egui::vec2(300.0, 150.0));
    h.run_steps(4);
    assert_eq!(h.ctx.memory(|m| m.focused()), None);
}

fn key(h: &mut Harness<'_, App>, k: Key) {
    h.key_press(k);
    h.run_steps(4);
}

fn typed(h: &mut Harness<'_, App>, s: &str) {
    h.event(egui::Event::Text(s.into()));
    h.run_steps(4);
}

/// The characters selected in the entered field: from and to.
fn selected(h: &Harness<'_, App>) -> (usize, usize) {
    let id = h.ctx.memory(|m| m.focused()).unwrap();
    let state = egui::TextEdit::load_state(&h.ctx, id).unwrap();
    let c = state.cursor.char_range().unwrap();
    (c.secondary.index.0, c.primary.index.0)
}

fn set(o: &mut LayoutObject, p: u32, v: u32) {
    let v = Value::Enum(v.into());
    o.style_raw = with_local_prop(&o.style_raw, SELF, NORMAL, p, Some(&v));
}

/// LAY-08 §2.3, §2.6: entering a field moves none of its lines, however
/// they are aligned, and whether or not all of them fit.
#[test]
fn entering_moves_no_line() {
    for (across, down, high) in [
        (1, 0, 130.0),
        (2, 0, 130.0),
        (3, 0, 130.0),
        (1, 1, 130.0),
        (2, 2, 130.0),
        (1, 0, 40.0),
        (3, 2, 40.0),
    ] {
        let mut h = run(notes(NOTE, high, |o| {
            set(o, prop::TEXT_ALIGN, across);
            set(o, prop::VERTICAL_ALIGN, down);
        }));
        let before = drawn(&h);
        assert!(before.len() >= 2, "{before:?}");
        // (A last space makes room for itself where text is added.)
        let same = |l: &&(String, Pos2)| across == 1 || l.0 != "Beds";
        click(&mut h, "The key");
        assert_eq!(selected(&h).1, 0);
        let after = drawn(&h);
        assert_eq!(before.len(), after.len(), "{across} {down} {high}");
        for (b, a) in before.iter().zip(&after).filter(|l| same(&l.0)) {
            assert_eq!(b, a, "{across} {down} {high}");
        }
        leave(&mut h);
        assert_eq!(drawn(&h), before);
    }
}

/// A click goes to its line, the arrows to the line above and below, and
/// Return begins a new one.
#[test]
fn the_pointer_and_the_arrows_find_the_lines() {
    let mut h = run(notes("alpha\rbeta\rgamma", 100.0, |_| {}));
    click(&mut h, "beta");
    assert_eq!(selected(&h), (6, 6));
    key(&mut h, Key::ArrowDown);
    assert_eq!(selected(&h), (11, 11));
    key(&mut h, Key::End);
    assert_eq!(selected(&h), (16, 16));
    key(&mut h, Key::ArrowUp);
    assert_eq!(selected(&h), (10, 10));
    key(&mut h, Key::ArrowUp);
    key(&mut h, Key::Home);
    assert_eq!(selected(&h), (0, 0));
    // Every line end counts as one character.
    h.key_press_modifiers(M::COMMAND, Key::A);
    h.run_steps(2);
    assert_eq!(selected(&h), (0, 16));
    click(&mut h, "gamma");
    key(&mut h, Key::ArrowUp);
    key(&mut h, Key::End);
    typed(&mut h, "s");
    key(&mut h, Key::Enter);
    typed(&mut h, "new");
    let lines = drawn(&h);
    let words: Vec<_> = lines.iter().map(|l| l.0.as_str()).collect();
    assert_eq!(words, ["alpha", "betas", "new", "gamma"]);
    leave(&mut h);
    assert_eq!(values(&h, "Bills", "Nom")[0], "alpha\rbetas\rnew\rgamma");
    assert_eq!(drawn(&h), lines);
}

/// A text of one line that gets a second one: both stay when it is left.
#[test]
fn a_second_line_stays_where_it_was_typed() {
    let mut h = run(notes("Oak", 60.0, |_| {}));
    click(&mut h, "Oak");
    key(&mut h, Key::End);
    key(&mut h, Key::Enter);
    typed(&mut h, "Elm");
    let lines = drawn(&h);
    assert_eq!(lines.len(), 2, "{lines:?}");
    leave(&mut h);
    assert_eq!(drawn(&h), lines);
    assert_eq!(values(&h, "Bills", "Nom")[0], "Oak\rElm");
}

/// Reading a field changes nothing: its line ends stay as they are, and the
/// record is not opened. Control and an arrow go to the next record.
#[test]
fn reading_the_lines_changes_nothing() {
    let text = "one\ntwo\r\nthree\t3\u{b}\rfour ";
    let mut h = run(notes(text, 100.0, |_| {}));
    click(&mut h, "two");
    for k in [Key::ArrowDown, Key::ArrowDown, Key::ArrowDown, Key::End] {
        key(&mut h, k);
    }
    assert_eq!(selected(&h).1, text.chars().count());
    assert!(h.state().editing.is_none());
    h.key_press_modifiers(M::COMMAND, Key::ArrowDown);
    h.run_steps(4);
    assert_eq!(h.state_mut().current_record(), Some(1));
    assert_eq!(values(&h, "Bills", "Nom"), [text, "B2"]);
}

/// APP-11: the lines of a value with styled words stay too, and the words
/// keep their styles while others are typed.
#[test]
fn styled_lines_stay() {
    let mut app = notes(NOTE, 130.0, |o| set(o, prop::TEXT_ALIGN, 2));
    let d = app.doc.as_mut().unwrap();
    let (t, f) = nom(d);
    let mut st = engine::Styled::plain(NOTE);
    let plain = fmstore::styled::CharStyle::plain(12, [0, 0, 0, 255]);
    let mut large = fmstore::styled::CharStyle::plain(18, [200, 0, 0, 255]);
    large.set_mask(fmstore::styled::mask::SIZE | fmstore::styled::mask::COLOR);
    st.chars = vec![(0, plain), (24, large), (28, plain)];
    d.db.set_styled(t, 0, engine::rep_key(f, 1), Some(st));
    let mut h = run(app);
    let before = drawn(&h);
    click(&mut h, "The key");
    let after = drawn(&h);
    let words = |l: &[(String, Pos2)]| l.iter().map(|l| l.0.clone()).collect::<Vec<_>>();
    assert_eq!(words(&before), words(&after));
    for (b, a) in before.iter().zip(&after) {
        assert_eq!(b.1.y, a.1.y, "{}", b.0);
        // ("Beds" makes room for its last space.)
        assert!(b.1.x == a.1.x || b.0 == "Beds", "{}", b.0);
    }
    typed(&mut h, "x");
    leave(&mut h);
    let d = h.state().doc.as_ref().unwrap();
    let styled =
        d.db.table(t)
            .unwrap()
            .styled(0, engine::rep_key(f, 1))
            .unwrap();
    assert_eq!(styled.text, format!("x{NOTE}"));
    assert!(styled.chars.iter().any(|c| c.0 == 25 && c.1.size() == 18));
}

/// More lines than fit: the line of the insertion point is always to be
/// seen, the page stays where it is, and the field shows its first line
/// again once it is left.
#[test]
fn the_lines_follow_the_insertion_point() {
    let lines: Vec<String> = (1..=9).map(|i| format!("Line {i}")).collect();
    let mut h = run(notes(&lines.join("\r"), 50.0, |_| {}));
    let (page, field) = places(&h);
    let before = drawn(&h);
    assert!(before.len() < 6, "{before:?}");
    click(&mut h, "Line 1");
    for line in &lines[1..] {
        key(&mut h, Key::ArrowDown);
        let seen = drawn(&h);
        let at = seen.iter().find(|l| l.0 == *line).expect(line).1;
        assert!(at.y < field.bottom() - 2.0, "{line}: {at:?} in {field:?}");
    }
    assert!(!drawn(&h).iter().any(|l| l.0 == "Line 1"));
    for line in lines[..8].iter().rev() {
        key(&mut h, Key::ArrowUp);
        assert!(drawn(&h).iter().any(|l| l.0 == *line), "{line}");
    }
    assert_eq!(drawn(&h), before);
    h.key_press_modifiers(M::CTRL, Key::End);
    h.run_steps(4);
    assert!(drawn(&h).iter().any(|l| l.0 == "Line 9"));
    assert_eq!(places(&h).0, page);
    leave(&mut h);
    assert_eq!(drawn(&h), before);
}

/// LOC-03: the questionable words of every line are underlined.
#[test]
fn questionable_words_are_underlined_in_every_line() {
    let words = fmstore::spelling::WordList::parse("fern\nmoss\nreed\n");
    crate::spelling_ui::set_main(Some(words));
    let mut h = run(notes("fern zqx\rmoss\rxzq reed", 100.0, |_| {}));
    click(&mut h, "moss");
    let mut marked = Vec::new();
    for s in &h.output().shapes {
        let egui::Shape::Text(t) = &s.shape else {
            continue;
        };
        for row in &t.galley.rows {
            let red = |v: &egui::epaint::Vertex| v.color == egui::Color32::RED;
            let seen: Vec<_> = row
                .visuals
                .mesh
                .vertices
                .iter()
                .filter(|v| red(v))
                .collect();
            if let (Some(a), Some(b)) = (seen.first(), seen.last()) {
                let under = a.pos.x.min(b.pos.x)..=a.pos.x.max(b.pos.x);
                let word = row
                    .glyphs
                    .iter()
                    .filter(|g| under.contains(&(g.pos.x + 1.0)));
                marked.push(word.map(|g| g.chr).collect::<String>());
            }
        }
    }
    crate::spelling_ui::set_main(None);
    assert_eq!(marked, ["zqx", "xzq"]);
}
