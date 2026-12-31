//! Fields renamed or deleted in Manage Database, on the layouts, as in
//! FileMaker Pro 26.0.1: a renamed field's labels take its new name; a
//! deleted field's boxes go, and its labels with them. A group fits what it
//! holds, before and after, and an empty one goes.

use std::collections::{BTreeMap, BTreeSet};

use engine::Database;
use fmp12::layouts::{Bounds, Layout, LayoutObject};
use fmp12::theme::{ObjectStyle, Theme};

use super::{Designer, ancestors, kind, reload_layouts, retype};
use crate::{App, display, look};

/// The names of a file's fields, by table and field id.
pub(crate) type Names = BTreeMap<(u32, u32), String>;

pub(crate) fn names(db: &Database) -> Names {
    let fields = |t: &engine::Table| {
        let of = |f: &engine::Field| ((t.id, f.id), f.name.clone());
        t.fields.iter().map(of).collect::<Vec<_>>()
    };
    db.tables.iter().flat_map(fields).collect()
}

/// The fields renamed or deleted: the name each had, and its new one.
type Changes = BTreeMap<(u32, u32), (String, Option<String>)>;

/// Whether a text in box `t` is close enough to a field in box `f` to be
/// its label.
fn close(t: &Bounds, f: &Bounds) -> bool {
    f.left - t.right <= 100.0
        && t.left - f.right < 100.0
        && f.top - t.bottom < 50.0
        && t.top - f.bottom < 50.0
}

/// Label `o` reads `name`. A text on one line gets a box as wide as it is:
/// its aligned edge or its middle stays, unless it would start before the
/// left edge of the page or of what `o` is in. One that wraps keeps its
/// width; its box grows downwards when it needs more lines.
fn rename(o: &mut LayoutObject, theme: Option<&Theme>, name: &str) {
    let was = o.text.clone().unwrap_or_default();
    retype(o, name.into());
    let mut lk = look::resolve(theme, &ObjectStyle::parse(&o.style_raw));
    let sizes = o.char_runs().into_iter().filter_map(|(_, s)| s.size);
    lk.font_size = sizes.max().map_or(lk.font_size, f32::from);
    if o.wraps() == Some(false) {
        let w = display::one_line_width(&lk, name).ceil() + 5.0;
        let own = o.paragraph_aligns().first().copied().unwrap_or(0);
        let align = own.checked_sub(1).unwrap_or(lk.align);
        let b = &mut o.bounds;
        match align {
            1 => b.left = ((b.left + b.right - w) / 2.0).round().max(0.0),
            2 => b.left = (b.right - w).max(0.0),
            _ => {}
        }
        b.right = b.left + w;
        return;
    }
    let w = o.bounds.right - o.bounds.left;
    let high = display::text_height(o, &lk, w, name);
    if high > display::text_height(o, &lk, w, &was) {
        o.bounds.bottom = o.bounds.bottom.max(o.bounds.top + high);
    }
}

/// Layout `l` after `changes`; false when it has nothing of them.
fn follow(db: &Database, l: &mut Layout, changes: &Changes) -> bool {
    let boxes: Vec<_> = (l.objects.iter())
        .filter(|o| o.kind == kind::FIELD)
        .filter_map(|o| {
            let (to, f, _) = o.field?;
            let t = db.table_of((to & 0xFFF) as u32)?;
            let (was, now) = changes.get(&(t.id, f as u32))?;
            Some((o.id, l.absolute(o), was, now))
        })
        .collect();
    let mut gone: BTreeSet<u64> = (boxes.iter().filter(|b| b.3.is_none()))
        .map(|b| b.0)
        .collect();
    let mut named = BTreeMap::new();
    for o in l.objects.iter().filter(|o| o.kind == kind::TEXT) {
        let at = l.absolute(o);
        let mut of = boxes.iter().filter(|b| o.text.as_ref() == Some(b.2));
        match of.find(|b| close(&at, &b.1)).map(|b| b.3) {
            Some(Some(name)) => {
                named.insert(o.id, name);
            }
            Some(None) => {
                gone.insert(o.id);
            }
            None => {}
        }
    }
    if gone.is_empty() && named.is_empty() {
        return false;
    }
    let changed = |o: &&LayoutObject| gone.contains(&o.id) || named.contains_key(&o.id);
    let around: Vec<u64> = (l.objects.iter().filter(changed))
        .flat_map(|o| ancestors(l, o))
        .collect();
    let theme = fmp12::theme::of_layout(&db.themes, l).map(|t| t.into_owned());
    for o in &mut l.objects {
        if let Some(name) = named.get(&o.id) {
            rename(o, theme.as_ref(), name);
        }
    }
    l.objects.retain(|o| !gone.contains(&o.id));
    // A group grows and shrinks with its labels too.
    let group = |l: &Layout, g| (l.objects.iter()).any(|o| o.id == g && o.kind == kind::GROUP);
    for g in around {
        if !group(l, g) {
            continue;
        }
        if l.objects.iter().any(|o| o.parent == Some(g)) {
            Designer::refit_group(l, g);
        } else {
            l.objects.retain(|o| o.id != g);
        }
    }
    true
}

impl App {
    /// The layouts after Manage Database's OK, `was` the names before it.
    /// In Layout Mode it is one more step to undo, and the changes not yet
    /// saved stay.
    pub(crate) fn layouts_follow(&mut self, was: &Names) {
        let Some(d) = self.doc.as_mut() else { return };
        let now = names(&d.db);
        // (The layouts of a deleted table stay as they are.)
        let kept = |t: u32| d.db.tables.iter().any(|x| x.id == t);
        let changes: Changes = (was.iter())
            .filter(|(f, name)| now.get(f) != Some(name) && kept(f.0))
            .map(|(f, name)| (*f, (name.clone(), now.get(f).cloned())))
            .collect();
        if changes.is_empty() {
            return;
        }
        let mut changed = BTreeSet::new();
        for i in 0..d.db.layouts.len() {
            let mut l = d.db.layouts[i].clone();
            if follow(&d.db, &mut l, &changes) {
                changed.insert(l.id);
                d.db.layouts[i] = l;
            }
        }
        reload_layouts(d);
        for ds in self.designer.iter_mut().chain(self.wins.designers()) {
            ds.end_text_edit();
            ds.checkpoint();
            follow(&d.db, &mut ds.layout, &changes);
            follow(&d.db, &mut ds.saved, &changes);
            ds.settle();
            ds.prune_selection();
        }
        // Undoing a step kept from Layout Mode would bring them back.
        self.edits.layout.take_if(|(l, _)| changed.contains(&l.id));
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use super::super::{LayoutOp, field_flags, new_style, run_layout_op};
    use super::*;
    use crate::journey_tests::J;
    use fmp12::schema::DataType;
    use fmp12::schema_edit::{Editor, FieldSpec};
    use fmp12::theme::{NORMAL, SELF, Value, prop, with_local_prop};

    /// An object: its id, its box (left, top, right, bottom) and its text,
    /// "[Town]" for the box of field Town.
    type Object = (u64, [f64; 4], &'static str);

    fn object(&(id, [left, top, right, bottom], text): &Object, d: &crate::Doc) -> LayoutObject {
        let bounds = Bounds {
            top,
            left,
            bottom,
            right,
        };
        let Some(name) = text.strip_prefix('[').and_then(|t| t.strip_suffix(']')) else {
            return LayoutObject {
                id,
                kind: kind::TEXT,
                bounds,
                style_raw: new_style(70),
                text: Some(text.into()),
                text_flags: Some(0),
                ..Default::default()
            };
        };
        let f = d.db.tables[0].field_by_name(name).unwrap().id;
        LayoutObject {
            id,
            kind: kind::FIELD,
            bounds,
            style_raw: new_style(61),
            field: Some((0x104000 | u64::from(d.db.occurrences[0].id), f.into(), 1)),
            field_flags: field_flags::FO_DEFAULT,
            ..Default::default()
        }
    }

    /// An invented file with a layout for each of `layouts`, the second one
    /// of another table.
    fn members(layouts: &[&[Object]]) -> J {
        let file = fmp12::schema_edit::new_file("Members").unwrap();
        let mut ed = Editor::open(&fmp12::File::from_bytes(file).unwrap()).unwrap();
        let t = ed.table_id("Members").unwrap();
        for n in ["Town", "Fee", "Red", "Blue"] {
            ed.add_field(t, &FieldSpec::new(n, DataType::Text)).unwrap();
        }
        ed.add_table("Visits").unwrap();
        let mut app = App::default();
        app.open("Members".into(), ed.finish().unwrap());
        let d = app.doc.as_mut().unwrap();
        let to = d.db.occurrences[0].id;
        for (i, all) in layouts.iter().enumerate() {
            if i == d.db.layouts.len() {
                let name = "Members".into();
                run_layout_op(d, 0, &LayoutOp::New { name, to }).unwrap();
            }
            d.db.layouts[i].objects = all.iter().map(|o| object(o, d)).collect();
        }
        let bytes = crate::saved_bytes(d, None).unwrap();
        let mut j = J::new();
        j.h.state_mut().open("Members".into(), bytes);
        j.run(3);
        j
    }

    /// Manage Database: each field given its new name, or deleted; OK.
    fn manage(j: &mut J, changes: &[(&str, Option<&str>)]) {
        assert!(j.menu(&["File", "Manage", "Database…"]));
        assert!(j.click("Fields"));
        for (field, name) in changes {
            assert!(j.click(field), "{field} in the list");
            if let Some(name) = name {
                assert!(j.type_into("Name:", name) && j.click("Change"));
            } else {
                assert!(j.click("Delete") && j.click("Delete"), "the question");
            }
        }
        assert!(j.click("OK"));
        j.run(3);
        assert!(j.app().manage_db.is_none());
    }

    /// The layouts as the file has them.
    fn stored(j: &J) -> Vec<Layout> {
        let bytes = crate::saved_bytes(j.app().doc.as_ref().unwrap(), None).unwrap();
        fmp12::layouts::layouts(&fmp12::File::from_bytes(bytes).unwrap()).unwrap()
    }

    /// The ids of the texts of `l` that read `text`.
    fn reading(l: &Layout, text: &str) -> Vec<u64> {
        let of = l.objects.iter().filter(|o| o.text.as_deref() == Some(text));
        let mut ids: Vec<u64> = of.map(|o| o.id).collect();
        ids.sort_unstable();
        ids
    }

    /// Field Town and texts on each side of it: 2, 4, 6, 8 and 10 are near
    /// enough to be its labels.
    const FORM: &[Object] = &[
        (1, [200.0, 100.0, 300.0, 120.0], "[Town]"),
        (2, [60.0, 100.0, 100.0, 115.0], "Town"),
        (3, [59.0, 104.0, 99.0, 119.0], "Town"),
        (4, [399.0, 100.0, 439.0, 115.0], "Town"),
        (5, [400.0, 104.0, 440.0, 119.0], "Town"),
        (6, [200.0, 36.0, 240.0, 51.0], "Town"),
        (7, [240.0, 35.0, 280.0, 50.0], "Town"),
        (8, [200.0, 169.0, 240.0, 184.0], "Town"),
        (9, [240.0, 170.0, 280.0, 185.0], "Town"),
        (10, [62.0, 75.0, 102.0, 90.0], "Town"),
        (11, [150.0, 100.0, 190.0, 115.0], "Town:"),
        (12, [150.0, 80.0, 190.0, 95.0], "TOWN"),
        (13, [200.0, 200.0, 300.0, 220.0], "[Fee]"),
        (14, [150.0, 200.0, 190.0, 215.0], "Fee"),
    ];
    const LIST: &[Object] = &[
        (1, [20.0, 5.0, 60.0, 20.0], "Town"),
        (2, [20.0, 40.0, 120.0, 60.0], "[Town]"),
        (3, [140.0, 5.0, 180.0, 20.0], "Fee"),
        (4, [140.0, 40.0, 240.0, 60.0], "[Fee]"),
    ];
    const OTHER: &[Object] = &[
        (1, [100.0, 20.0, 200.0, 40.0], "[Red]"),
        (2, [50.0, 20.0, 90.0, 35.0], "Town"),
    ];

    /// The limits, the capitals and the colon are FileMaker Pro 26.0.1's.
    #[test]
    fn a_renamed_fields_labels_follow_on_every_layout() {
        let mut j = members(&[FORM, LIST, OTHER]);
        let before = stored(&j);
        manage(&mut j, &[("Town", Some("City"))]);
        let after = stored(&j);
        assert_eq!(reading(&after[0], "City"), [2, 4, 6, 8, 10]);
        assert_eq!(reading(&after[0], "Town"), [3, 5, 7, 9]);
        assert_eq!(reading(&after[0], "Town:"), [11]);
        assert_eq!(reading(&after[0], "TOWN"), [12]);
        assert_eq!(reading(&after[1], "City"), [1]);
        assert_eq!(after[2], before[2]);
        assert_eq!(j.app().doc.as_ref().unwrap().layouts, after);
    }

    #[test]
    fn a_deleted_fields_boxes_and_labels_go() {
        let mut j = members(&[FORM, LIST, OTHER]);
        let before = stored(&j);
        manage(&mut j, &[("Town", None)]);
        let after = stored(&j);
        let ids = |l: &Layout| {
            let mut ids: Vec<u64> = l.objects.iter().map(|o| o.id).collect();
            ids.sort_unstable();
            ids
        };
        assert_eq!(ids(&after[0]), [3, 5, 7, 9, 11, 12, 13, 14]);
        assert_eq!(ids(&after[1]), [3, 4]);
        assert_eq!(after[2], before[2]);
    }

    /// A group closes up around what is left of it, one left empty goes, and
    /// one whose label gets longer holds it.
    #[test]
    fn groups_fit_what_is_left() {
        let form: &[Object] = &[
            (1, [100.0, 20.0, 200.0, 40.0], "[Fee]"),
            (2, [50.0, 20.0, 90.0, 35.0], "Fee"),
            (3, [100.0, 60.0, 200.0, 80.0], "[Fee]"),
            (4, [50.0, 60.0, 90.0, 75.0], "Fee"),
            (5, [220.0, 60.0, 280.0, 75.0], "a year"),
            (6, [100.0, 100.0, 200.0, 120.0], "[Town]"),
            (7, [210.0, 100.0, 240.0, 115.0], "Town"),
        ];
        let mut j = members(&[form]);
        let app = j.h.state_mut();
        app.enter_layout();
        let ds = app.designer.as_mut().unwrap();
        for ids in [&[1, 2][..], &[3, 4, 5], &[6, 7]] {
            ds.select(ids.iter().copied());
            ds.group();
        }
        ds.apply(app.doc.as_mut().unwrap());
        app.dirty = true;
        manage(&mut j, &[("Fee", None), ("Town", Some("Town of birth"))]);
        let after = &stored(&j)[0];
        let at = |id| {
            let o = after.objects.iter().find(|o| o.id == id)?;
            let b = after.absolute(o);
            Some([b.left, b.top, b.right, b.bottom])
        };
        let around = |id| at(after.objects.iter().find(|o| o.id == id)?.parent?);
        assert_eq!(after.objects.len(), 5, "{:?}", after.objects);
        assert_eq!(at(5), Some([220.0, 60.0, 280.0, 75.0]));
        assert_eq!(around(5), at(5));
        let label = at(7).unwrap();
        assert!(label[0] == 210.0 && label[2] > 240.0, "{label:?}");
        assert_eq!(around(7), Some([100.0, 100.0, label[2], 120.0]));
    }

    /// Two names swapped, and a field renamed twice, in one visit.
    #[test]
    fn swapped_names_come_out_right() {
        let form: &[Object] = &[
            (1, [100.0, 20.0, 200.0, 40.0], "[Red]"),
            (2, [50.0, 20.0, 90.0, 35.0], "Red"),
            (3, [100.0, 50.0, 200.0, 70.0], "[Blue]"),
            (4, [50.0, 50.0, 90.0, 65.0], "Blue"),
            (5, [100.0, 80.0, 200.0, 100.0], "[Fee]"),
            (6, [50.0, 80.0, 90.0, 95.0], "Fee"),
        ];
        let mut j = members(&[form]);
        let changes = [
            ("Red", Some("Hue")),
            ("Blue", Some("Red")),
            ("Hue", Some("Blue")),
            ("Fee", Some("Price")),
            ("Price", Some("Cost")),
        ];
        manage(&mut j, &changes);
        let after = &stored(&j)[0];
        assert_eq!(reading(after, "Blue"), [2]);
        assert_eq!(reading(after, "Red"), [4]);
        assert_eq!(reading(after, "Cost"), [6]);
    }

    /// Layout Mode open with a move not saved yet: the move stays, and the
    /// file has the labels without it. The labels are one more step to undo.
    #[test]
    fn an_open_layout_keeps_its_changes_and_follows() {
        let mut j = members(&[FORM, LIST]);
        let app = j.h.state_mut();
        app.enter_layout();
        let ds = app.designer.as_mut().unwrap();
        ds.select([14]);
        ds.nudge(-7.0, 0.0);
        manage(&mut j, &[("Town", Some("City")), ("Fee", None)]);
        let left = |l: &Layout, id| l.objects.iter().find(|o| o.id == id).map(|o| o.bounds.left);
        let after = stored(&j);
        assert_eq!(reading(&after[0], "City"), [2, 4, 6, 8, 10]);
        assert_eq!((left(&after[0], 13), left(&after[0], 14)), (None, None));
        let ds = j.h.state_mut().designer.as_mut().unwrap();
        assert_eq!(reading(&ds.layout, "City"), [2, 4, 6, 8, 10]);
        assert_eq!((left(&ds.layout, 13), left(&ds.layout, 14)), (None, None));
        ds.undo();
        assert!(reading(&ds.layout, "City").is_empty());
        assert_eq!(left(&ds.layout, 13), Some(200.0));
        assert_eq!(left(&ds.layout, 14), Some(143.0));
        ds.undo();
        assert_eq!(left(&ds.layout, 14), Some(150.0));
        ds.redo();
        ds.redo();
        assert_eq!(reading(&ds.layout, "City"), [2, 4, 6, 8, 10]);
        assert_eq!(left(&ds.layout, 14), None);
    }

    /// In a window behind, too: saving its layout keeps the new names.
    #[test]
    fn a_layout_open_behind_follows() {
        let mut j = members(&[FORM, LIST]);
        let app = j.h.state_mut();
        let first = app.front_name();
        app.new_window();
        app.enter_layout();
        let ds = app.designer.as_mut().unwrap();
        ds.select([14]);
        ds.nudge(-7.0, 0.0);
        app.select_window(&first);
        app.open_manage_database();
        let mut dlg = app.manage_db.take().unwrap();
        let t = &app.doc.as_ref().unwrap().db.tables[0];
        let (t, f) = (t.id, t.field_by_name("Town").unwrap().id);
        dlg.edit(move |ed| ed.rename_field(t, f, "City")).unwrap();
        app.commit_manage_database(&dlg).unwrap();
        let ds = app.wins.designers().next().unwrap();
        assert_eq!(reading(&ds.layout, "City"), [2, 4, 6, 8, 10]);
        ds.apply(app.doc.as_mut().unwrap());
        let after = &stored(&j)[0];
        assert_eq!(reading(after, "City"), [2, 4, 6, 8, 10]);
        let moved = after.objects.iter().find(|o| o.id == 14).unwrap();
        assert_eq!(moved.bounds.left, 143.0);
    }

    /// A box on one line is as wide as the name: its aligned edge or its
    /// middle stays, but it starts on the page. One that wraps keeps its
    /// width and grows downwards, for more lines only.
    #[test]
    fn a_labels_box_fits_its_new_name() {
        let j = members(&[&[]]);
        let db = &j.app().doc.as_ref().unwrap().db;
        let theme = fmp12::theme::of_layout(&db.themes, &db.layouts[0]);
        let label = |align, flags, name: &str| {
            let align = Some(Value::Enum(align));
            let style = with_local_prop(
                &new_style(70),
                SELF,
                NORMAL,
                prop::TEXT_ALIGN,
                align.as_ref(),
            );
            let mut o = LayoutObject {
                kind: kind::TEXT,
                bounds: Bounds {
                    top: 20.0,
                    left: 60.0,
                    bottom: 40.0,
                    right: 100.0,
                },
                style_raw: style,
                text: Some("Town".into()),
                text_flags: Some(flags),
                ..Default::default()
            };
            rename(&mut o, theme.as_deref(), name);
            assert_eq!(o.text.as_deref(), Some(name));
            o.bounds
        };
        let long = "Town of birth";
        let left = label(1, 0, long);
        let wide = left.right - left.left;
        assert!(left.left == 60.0 && wide > 40.0, "{left:?}");
        let middle = label(2, 0, long);
        assert!(
            (middle.left + middle.right - 160.0).abs() <= 1.0,
            "{middle:?}"
        );
        let right = label(3, 0, long);
        assert_eq!((right.left, right.right), (100.0 - wide, 100.0));
        let short = label(3, 0, "To");
        assert!(short.left > 60.0 && short.right == 100.0, "{short:?}");
        let longer = label(3, 0, "The town where the member was born");
        assert!(longer.left == 0.0 && longer.right > 100.0, "{longer:?}");
        for b in [left, middle, right, short, longer] {
            assert_eq!((b.top, b.bottom), (20.0, 40.0));
        }
        let lines = label(1, 2, long);
        assert_eq!((lines.left, lines.right, lines.top), (60.0, 100.0, 20.0));
        assert!(lines.bottom > 40.0, "{lines:?}");
        assert_eq!(label(1, 2, "City").bottom, 40.0);
    }
}
