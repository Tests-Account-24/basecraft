//! Manage Themes and Change Theme through the windows (LAY-04 §2.1, §2.8;
//! VIS-80, VIS-84).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use fmstore::themes as th;

use super::*;
use crate::ui_tests::{harness_for, shop_app};

/// [`shop_app`] with `n` themes made in the file, « T1 » and on.
fn themed(n: usize) -> App {
    let mut app = shop_app();
    let d = app.doc.as_mut().unwrap();
    let mut b = d.file.bytes().to_vec();
    for i in 1..=n {
        let id = th::duplicate_theme(&mut b, 1, "x", fmp12::save::AUTHOR, storage()).unwrap();
        let name = format!("T{i}");
        th::rename_theme(&mut b, id, &name, fmp12::save::AUTHOR, storage()).unwrap();
    }
    d.file = d.file.replaced(b).unwrap();
    d.db.themes = fmp12::theme::themes(&d.file).unwrap();
    app
}

fn catalogue(h: &Harness<'_, App>) -> Vec<String> {
    let d = h.state().doc.as_ref().unwrap();
    let cat = th::read_theme_catalogue(d.file.bytes()).unwrap();
    cat.into_values().map(|t| t.name).collect()
}

/// The list rows, top to bottom.
fn rows(h: &Harness<'_, App>) -> Vec<(f32, String)> {
    let mut v: Vec<_> = (h.query_all_by_role(Role::ListItem))
        .filter_map(|n| Some((n.rect().top(), n.accesskit_node().label()?)))
        .collect();
    v.sort_by(|a, b| a.0.total_cmp(&b.0));
    v
}

fn open(app: App) -> Harness<'static, App> {
    let mut h = harness_for(app);
    h.run_steps(3);
    h.state_mut().open_manage_themes();
    h.run_steps(3);
    h
}

/// §2.8: the main window waits behind the dialog; Escape cancels it.
#[test]
fn manage_themes_is_modal() {
    let mut h = open(themed(1));
    h.get_by_label(tr("File")).click();
    h.run_steps(3);
    assert!(h.query_by_label("Manage").is_none(), "the File menu opened");
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    assert!(h.state().manage_themes.is_none());
}

/// The file changed under the dialog (nothing in the window can do it):
/// OK keeps the file as it is and says so; with no theme changed, OK
/// closes and writes nothing.
#[test]
fn a_changed_file_is_not_overwritten() {
    for touched in [false, true] {
        let mut h = open(themed(1));
        if touched {
            h.get_by_label_contains("T1 ").click();
            h.run_steps(2);
            h.get_by_label("Duplicate").click();
            h.run_steps(2);
        }
        let d = h.state_mut().doc.as_mut().unwrap();
        d.db.add_table(&mut d.file, "Later").unwrap();
        let now = d.file.bytes().to_vec();
        h.get_by_label("OK").click();
        h.run_steps(3);
        assert!(h.state().manage_themes.is_none());
        assert_eq!(h.state().error.is_some(), touched);
        let d = h.state().doc.as_ref().unwrap();
        assert!(d.file.bytes() == &now[..], "the table is lost");
    }
}

/// Every theme can be reached: the list scrolls, and a theme just
/// duplicated comes into view.
#[test]
fn every_theme_is_listed() {
    let mut h = open(themed(14));
    h.get_by_label_contains("T1 ").click();
    h.run_steps(2);
    h.get_by_label("Duplicate").click();
    h.run_steps(6);
    let all = rows(&h);
    let copy = all.iter().find(|r| r.1.starts_with("T1 Copy")).unwrap();
    let list = h.get_by_label("Theme list").rect();
    assert!(
        list.top() <= copy.0 && copy.0 + 19.0 <= list.bottom(),
        "{copy:?} outside {list:?}"
    );
    h.get_by_label("OK").click();
    h.run_steps(3);
    assert_eq!(catalogue(&h).len(), 16);
}

/// Rename and the refusal alert come over the modal dialog and answer.
#[test]
fn small_windows_over_the_dialog() {
    let mut h = open(themed(1));
    h.get_by_label_contains("T1 ").click();
    h.run_steps(2);
    let window = tr("Set Theme Name");
    let shown = |h: &Harness<'_, App>| h.query_by_label(window).is_some();
    // Escape closes the small window only.
    h.get_by_label("Rename...").click();
    h.run_steps(3);
    assert!(shown(&h));
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    assert!(!shown(&h) && h.state().manage_themes.is_some());
    h.get_by_label("Rename...").click();
    h.run_steps(3);
    h.get_by_label(window).get_by_role(Role::TextInput).click();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.event(egui::Event::Text("ThY".into()));
    h.run_steps(2);
    h.get_by_label(window).get_by_label("OK").click();
    h.run_steps(3);
    // The supplied theme is used by the layouts.
    h.get_by_label_contains("] ").click();
    h.run_steps(2);
    h.get_by_label("Delete").click();
    h.run_steps(3);
    h.get_by_label_contains("cannot be deleted");
    h.get_all_by_label("OK").last().unwrap().click();
    h.run_steps(3);
    assert!(h.query_by_label_contains("cannot be deleted").is_none());
    h.get_by_label("OK").click();
    h.run_steps(3);
    assert!(catalogue(&h).contains(&"ThY".to_string()));
}

/// §2.1: Change Theme lists the file's own themes first, then the others
/// under their family; the layout's theme is in view.
#[test]
fn change_theme_order() {
    let mut app = themed(20);
    let i = app.layout;
    app.doc.as_mut().unwrap().layouts[i].theme = 1;
    app.enter_layout();
    let d = app.doc.as_ref().unwrap();
    app.designer.as_mut().unwrap().open_change_theme(d);
    let mut h = harness_for(app);
    h.run_steps(6);
    let all = rows(&h);
    let at = |s: &str| all.iter().position(|r| r.1 == s).unwrap();
    let family = all.len() - 2;
    assert_eq!(at(tr("Custom themes")) + 1, at("T1"));
    assert_eq!(at("T20") + 1, family);
    let list = h.get_by_label(tr("Themes")).rect();
    let last = all[family + 1].0;
    assert!(
        list.top() <= last && last + 19.0 <= list.bottom(),
        "{last} outside {list:?}"
    );
}

/// `16` as BaseCraft 0.1.0 to 0.1.4 wrote it, which FileMaker cannot read.
fn private_form(styles: &[th::Style]) -> Vec<u8> {
    use fmstore::layouts::{Block, Prop, Value};
    let ints = |v: &[(u8, u64)]| v.iter().map(|&(n, i)| (n, Value::Int(i))).collect();
    let bytes = |b: Block| Value::Bytes(b.encode());
    let prop = |(&n, p): (&u64, &Prop)| match p {
        Prop::Int(v) => (1, bytes(Block(ints(&[(1, n), (3, *v)])))),
        Prop::Color(c) => {
            let c = (1..=4).zip(c).map(|(i, x)| (i, Value::F32(*x as f32)));
            let c = (5, bytes(Block(c.collect())));
            (1, bytes(Block(vec![(1, Value::Int(n)), c])))
        }
        Prop::Other(raw) => (1, Value::Bytes(raw.clone())),
    };
    let mut b = Block::default();
    for s in styles {
        let text = |s: &String| Value::Bytes(s.clone().into_bytes());
        let mut r = Block(ints(&[(1, s.class)]));
        r.0.extend(s.custom.iter().map(|id| (2, text(id))));
        r.0.push((3, bytes(Block(s.props.iter().map(prop).collect()))));
        r.0.extend(s.name.iter().map(|n| (4, text(n))));
        r.0.push((5, Value::Bytes(s.rules.clone())));
        b.0.push((1, bytes(r)));
    }
    b.0.push((2, Value::Bytes(b"BaseCraft styles 1".to_vec())));
    b.encode()
}

/// What BaseCraft 0.1.4 drew with such styles: `.self` alone, whole points,
/// then the override blocks saved into the style.
fn private_theme(styles: &[th::Style]) -> fmp12::theme::Theme {
    use fmp12::theme::{Length, NORMAL, ObjectStyle, Rgba, SELF, Unit, Value};
    use fmstore::layouts::{Block, Prop, Value as V};
    let value = |id: u64, p: &Prop| match *p {
        Prop::Other(_) => unreachable!(),
        Prop::Color(c) => {
            let [r, g, b, a] = c.map(|x| x as f32);
            Value::Color(Rgba { r, g, b, a })
        }
        Prop::Int(v) => {
            let (value, unit) = (v as f64, Unit::Pt);
            let pt = Length { value, unit };
            match id {
                32..=35 => Value::Pair(pt, pt),
                28..=31 | 69 | 101..=110 => Value::Length(pt),
                _ => Value::Enum(v as i64),
            }
        }
    };
    let mut t = fmp12::theme::Theme::default();
    for s in styles {
        let own = s.props.iter().map(|(&n, p)| (n as u32, value(n, p)));
        let mut rules = fmp12::theme::Rules::from([((SELF, NORMAL), own.collect())]);
        let raw = Block(vec![(1, V::Bytes(s.rules.clone()))]).encode();
        for (at, p) in ObjectStyle::parse(&raw).local {
            rules.entry(at).or_default().extend(p);
        }
        let key = (s.class as u32, s.custom.clone().unwrap_or_default());
        t.styles.insert(key, rules);
    }
    t
}

/// Issue 62: a file with themes BaseCraft 0.1.4 wrote looks as it did, in
/// every style and state; opening it changes nothing, and any save writes
/// the themes in FileMaker's form.
#[test]
fn private_themes_look_the_same_and_are_saved_in_filemakers_form() {
    use fmp12::theme::ObjectStyle;
    use fmstore::layouts::Prop;
    let mut styles = th::neutral_styles();
    // The user's: a default changed, and a style of each class.
    let red = Prop::Color([1.0, 0.0, 0.0, 1.0]);
    let mut over = th::ObjectStyle::default_for(61);
    over.states
        .insert((1, 2), [(fmstore::layouts::PROP_FILL, red.clone())].into());
    over.states.insert((3, 1), [(65, Prop::Int(2))].into());
    over.states.insert((2, 1), [(24, Prop::Int(5))].into());
    let rules = over.encode().bytes(1).unwrap().to_vec();
    let field = styles.iter_mut().find(|s| s.class == 61).unwrap();
    field.props.insert(69, Prop::Int(18));
    field.rules = rules.clone();
    for class in [50, 51, 61, 62, 63, 64, 65, 66, 70, 78, 79, 80, 82, 84] {
        let own = [(20, red.clone()), (28, Prop::Int(3)), (32, Prop::Int(6))];
        let more = [(69, Prop::Int(9)), (74, Prop::Int(3)), (101, Prop::Int(4))];
        styles.push(th::Style {
            class,
            custom: Some(format!("FM-{class}")),
            name: Some(format!("Mine {class}")),
            props: own.into_iter().chain(more).collect(),
            rules: rules.clone(),
        });
    }
    let mut app = shop_app();
    let mut bytes = app.doc.as_ref().unwrap().file.bytes().to_vec();
    let old = th::Theme {
        style: private_form(&styles),
        ..th::basecraft_theme()
    };
    let id = th::add_theme(&mut bytes, &old, fmp12::save::AUTHOR, storage()).unwrap();
    app.open("Shop".into(), bytes.clone());
    let d = app.doc.as_mut().unwrap();
    assert!(d.file.bytes() == &bytes[..], "opening rewrites the file");
    let themes = d.db.themes.clone();
    let new = themes.iter().find(|t| t.number == id).unwrap();
    assert_eq!(new.names["FM-61"], "Mine 61");
    let mut old = private_theme(&styles);
    (old.fonts, old.faces) = (new.fonts.clone(), new.faces.clone());
    let drawn = |t: &fmp12::theme::Theme, s: &ObjectStyle, state| {
        let mut l = crate::look::resolve_in(Some(t), s, state);
        // Of buttons alone (svg.rs), which have none.
        l.icon_color = None;
        // Only FileMaker's form says where a checkbox and its text stand.
        l.item = None;
        // Only FileMaker's form leaves room for a list's icon.
        if matches!(s.object_type, 62 | 63 | 66) {
            l.padding[1] = 0.0;
        }
        format!("{l:?}")
    };
    for object_type in [0, 20, 32, 34, 38, 40].into_iter().chain(50..=92) {
        for name in [String::new(), format!("FM-{object_type}")] {
            let s = ObjectStyle {
                object_type,
                name,
                ..Default::default()
            };
            for state in 1..=20 {
                // The background part is white, which is how it was drawn.
                if object_type != 20 {
                    assert_eq!(drawn(new, &s, state), drawn(&old, &s, state), "{s:?}");
                }
            }
        }
    }
    let magic = |b: &[u8]| {
        let f = fmstore::tree::scan_items(b).unwrap();
        f.iter()
            .any(|(_, v)| v.windows(18).any(|w| w == b"BaseCraft styles 1"))
    };
    let saved = d.db.save(&d.file).unwrap();
    assert!(magic(&bytes) && !magic(&saved));
    let file = fmp12::File::from_bytes(saved).unwrap();
    let after = fmp12::theme::themes(&file).unwrap();
    let find = |l: &[fmp12::theme::Theme]| {
        let t = l.iter().find(|t| t.number == id).unwrap();
        format!("{:?}", (&t.styles, &t.names))
    };
    assert_eq!(find(&after), find(&themes));
}

/// Issue 62: FileMaker draws no tabs, lines or dots whose theme gives them
/// no look, and begins a field's text at its border. So both of BaseCraft's
/// own themes (a new file's, and the one for a file without any) name what
/// BaseCraft draws by itself, and nothing looks different here. The room
/// around a field's text is that of a layout without a theme.
#[test]
fn own_themes_name_what_basecraft_draws_by_itself() {
    use fmp12::theme::{DOT, INNER_BORDER, NORMAL, ObjectStyle, SELF, TEXT, Theme, prop};
    const TAB: u32 = 9;
    const TAB_ROOM: u32 = 10;
    const DOTS: u32 = 27;
    let mut bytes = fmp12::schema_edit::new_file("New").unwrap();
    let own = th::basecraft_theme();
    th::add_theme(&mut bytes, &own, fmp12::save::AUTHOR, storage()).unwrap();
    let file = fmp12::File::from_bytes(bytes).unwrap();
    let themes = fmp12::theme::themes(&file).unwrap();
    assert_eq!(themes.len(), 2);
    // The blank file is made with them (`fmp12/examples/mkblank.rs`).
    for t in th::read_theme_catalogue(file.bytes())
        .unwrap()
        .into_values()
    {
        assert!(th::with_own_looks(&t.style) == t.style, "{}", t.internal_id);
    }
    let style = |object_type| ObjectStyle {
        object_type,
        ..Default::default()
    };
    let r = egui::Rect::from_min_size(egui::pos2(10.0, 10.0), egui::vec2(200.0, 1.0));
    let line = fmp12::layouts::LayoutObject {
        kind: 4,
        ..Default::default()
    };
    for t in &themes {
        let named = |class: u32, part: u32, p: u32| {
            let rules = t.styles[&(class, String::new())].get(&(part, NORMAL));
            rules.is_some_and(|r| r.contains_key(&p))
        };
        assert!(named(50, SELF, prop::BORDER_WIDTH), "a line");
        assert!(named(81, SELF, prop::COLOR), "the tabs' names");
        assert!(
            named(82, TEXT, prop::HEIGHT) && named(82, TAB, prop::BACKGROUND_COLOR),
            "tabs"
        );
        assert!(
            named(91, DOT, prop::WIDTH) && named(91, DOTS, prop::HEIGHT),
            "dots"
        );
        for class in [61, 64, 65, 79, 80] {
            let room = (0..4).all(|i| named(class, INNER_BORDER, prop::PADDING + i));
            assert!(room, "the room around the text of {class}");
        }
        for menu in [62, 63, 66] {
            // (A padding would take room from the arrow or calendar.)
            assert!((117..=120).all(|p| named(menu, TEXT, p)), "{menu}");
            assert!(!named(menu, INNER_BORDER, prop::PADDING), "{menu}");
        }
        // The same theme without all that.
        let mut bare = t.clone();
        for ((class, _), rules) in &mut bare.styles {
            let new = [INNER_BORDER, TAB, TAB_ROOM, DOT, DOTS];
            let menu = [62, 63, 66].contains(class);
            rules.retain(|(part, _), _| !new.contains(part) && !(menu && *part == TEXT));
            if *class == 50 {
                let own = rules.get_mut(&(SELF, NORMAL)).unwrap();
                own.retain(|p, _| !(20..32).contains(p));
            }
        }
        // (The names of tabs have greys of their own here.)
        for class in (51..=92).filter(|c| *c != 81) {
            for state in 1..=20 {
                let look = |t: &Theme| crate::look::resolve_in(Some(t), &style(class), state);
                let (own, mut plain) = (look(t), look(&bare));
                if matches!(class, 61..=66 | 79 | 80) {
                    plain.padding = print::look::default_padding(class);
                }
                let [own, plain] = [own, plain].map(|l| format!("{l:?}"));
                assert_eq!(own, plain, "{class} in state {state}");
            }
        }
        let drawn = |t: &Theme| {
            let lk = crate::look::resolve(Some(t), &style(50));
            format!("{:?}", crate::display::render(&line, &lk, r, None).0)
        };
        assert_eq!(drawn(t), drawn(&bare));
    }
}
