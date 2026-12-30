//! What `save_layouts` stores when objects change container, and values a
//! save once lost: LAY-02 §2.6, §2.8–§2.10, LAY-06 §2.4, LAY-09 §2.5,
//! LAY-14 §2.3, STO-03b §2.7, CAL-42b §2.4, REC-08 §2.3.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use fmp12::File;
use fmp12::layouts::{Bounds, Layout, LayoutObject, anchor, kind, layouts};
use fmp12::save::{save_layouts, text_literal_tokens};
use fmstore::layouts::{IN_PORTAL, LayoutObjects, OBJ_TAB_CONTROL, Value, read_layouts};

const TOP: u64 = anchor::LEFT | anchor::TOP;

fn at(top: f64, left: f64, bottom: f64, right: f64) -> Bounds {
    Bounds {
        top,
        left,
        bottom,
        right,
    }
}

/// A blank file's first layout with parts, its body 900 points high and
/// empty.
struct Doc {
    file: File,
    ls: Vec<Layout>,
    i: usize,
}

impl Doc {
    fn new() -> Doc {
        let file = File::from_bytes(include_bytes!("../assets/blank.fmp12").to_vec()).unwrap();
        let mut ls = layouts(&file).unwrap();
        let i = ls.iter().position(|l| !l.parts.is_empty()).unwrap();
        ls[i].objects.clear();
        ls[i].tab_order.clear();
        ls[i].parts.retain(|p| p.kind == 4);
        ls[i].parts[0].top = 0.0;
        ls[i].parts[0].height = 900.0;
        let mut d = Doc { file, ls, i };
        d.save();
        d
    }
    fn l(&mut self) -> &mut Layout {
        &mut self.ls[self.i]
    }
    fn o(&mut self, id: u64) -> &mut LayoutObject {
        let l = &mut self.ls[self.i];
        l.objects.iter_mut().find(|o| o.id == id).unwrap()
    }
    fn front(&mut self, o: LayoutObject) {
        self.l().objects.insert(0, o);
    }
    fn put(&mut self, id: u64, parent: Option<u64>, bounds: Bounds) {
        let o = self.o(id);
        (o.parent, o.bounds) = (parent, bounds);
    }
    /// Saves, checks the file, and reads it again.
    fn save(&mut self) -> LayoutObjects {
        let bytes = save_layouts(&self.file, &self.ls).unwrap();
        self.reopen(bytes);
        self.stored()
    }
    fn reopen(&mut self, bytes: Vec<u8>) {
        assert_eq!(fmstore::update::check_layout(&bytes).unwrap(), []);
        self.file = File::from_bytes(bytes).unwrap();
        self.ls = layouts(&self.file).unwrap();
    }
    fn stored(&self) -> LayoutObjects {
        let objs = fmstore::layouts::read_objects(self.file.bytes(), self.ls[self.i].id).unwrap();
        // LAY-02 §2.6, §2.8: an object is stacked and on a part, or in one
        // container's field 6.
        let parts = read_layouts(self.file.bytes()).unwrap()[&self.ls[self.i].id].clone();
        let listed: Vec<u32> = (parts.parts.iter().flatten())
            .flat_map(|p| p.objects.clone())
            .collect();
        for o in &objs.objects {
            let held = objs.objects.iter().flat_map(|c| kids(&objs, c.id));
            let held = held.filter(|c| *c == o.id).count();
            let stacked = objs.stacking.iter().filter(|x| **x == o.id).count();
            let on_part = listed.iter().filter(|x| **x == o.id).count();
            assert_eq!((held + stacked, on_part), (1, stacked), "object {}", o.id);
            let portal = (objs.objects.iter())
                .any(|c| c.kind == kind::PORTAL && kids(&objs, c.id).contains(&o.id));
            assert_eq!(o.flags & IN_PORTAL != 0, portal, "object {}", o.id);
        }
        objs
    }
}

fn kids(objs: &LayoutObjects, id: u32) -> Vec<u32> {
    let all = objs.get(id).unwrap().record.all(6);
    all.filter_map(|v| match v {
        Value::Int(i) => u32::try_from(*i).ok(),
        _ => None,
    })
    .collect()
}

fn object(id: u64, kind: u64, bounds: Bounds) -> LayoutObject {
    LayoutObject {
        id,
        kind,
        bounds,
        options: TOP,
        style_raw: fmp12::theme::with_object_type(&[], if kind == 1 { 61 } else { 70 }),
        ..Default::default()
    }
}

fn field(d: &mut Doc, id: u64, bounds: Bounds) -> LayoutObject {
    LayoutObject {
        field: Some((d.l().table_occurrence, 1, 1)),
        repetitions: 1,
        ..object(id, kind::FIELD, bounds)
    }
}

fn portal(d: &mut Doc, id: u64, bounds: Bounds) -> LayoutObject {
    LayoutObject {
        portal: Some((d.l().table_occurrence, 2, 1)),
        ..object(id, kind::PORTAL, bounds)
    }
}

/// Four fields down the layout (1–4), saved.
fn fields() -> Doc {
    let mut d = Doc::new();
    for (id, top) in [(1, 50.0), (2, 100.0), (3, 300.0), (4, 350.0)] {
        let f = field(&mut d, id, at(top, 20.0, top + 20.0, 120.0));
        d.front(f);
    }
    assert_eq!(d.save().tab_order, [1, 2, 3, 4]);
    d
}

/// Findings 386, 456, 462: a saved group ungrouped keeps its members, and
/// the tab order follows no intermediate place.
#[test]
fn grouping_and_ungrouping_saved_objects() {
    let mut d = fields();
    d.put(3, Some(9), at(0.0, 0.0, 20.0, 100.0));
    d.put(4, Some(9), at(50.0, 0.0, 70.0, 100.0));
    d.front(object(9, 8, at(300.0, 20.0, 370.0, 120.0)));
    let objs = d.save();
    assert_eq!(objs.tab_order, [1, 2, 3, 4]);
    assert_eq!(kids(&objs, 9).len(), 2);
    // One taken out, then the group undone.
    d.put(4, None, at(350.0, 20.0, 370.0, 120.0));
    assert_eq!(d.save().tab_order, [1, 2, 3, 4]);
    d.put(3, None, at(300.0, 20.0, 320.0, 120.0));
    d.l().objects.retain(|o| o.id != 9);
    let objs = d.save();
    assert!(objs.get(9).is_none());
    assert_eq!(objs.tab_order, [1, 2, 3, 4]);
    assert_eq!(objs.get(3).unwrap().bounds.unwrap().top, 300.0);
    // A group at the corner: its members' bounds do not change.
    d.put(1, Some(10), at(50.0, 20.0, 70.0, 120.0));
    d.front(object(10, 8, at(0.0, 0.0, 70.0, 120.0)));
    d.save();
    d.put(1, None, at(50.0, 20.0, 70.0, 120.0));
    d.l().objects.retain(|o| o.id != 10);
    assert!(d.save().get(1).is_some());
}

/// Findings 377, 387: into a portal and a tab panel, out of them, and a
/// container deleted after an object left it. [`Doc::stored`] checks where
/// each object is listed and the portal bit.
#[test]
fn objects_dragged_into_and_out_of_containers() {
    let mut d = fields();
    let p = portal(&mut d, 20, at(500.0, 0.0, 600.0, 300.0));
    d.l().objects.push(p);
    d.l().objects.push(LayoutObject {
        active_child: Some(31),
        ..object(30, kind::TAB_CONTROL, at(700.0, 0.0, 800.0, 300.0))
    });
    for id in [31, 32] {
        d.l().objects.push(LayoutObject {
            parent: Some(30),
            text: Some(format!("tab {id}")),
            tab: Some((id as u32, 60)),
            ..object(id, kind::TAB_PANEL, at(0.0, 0.0, 100.0, 300.0))
        });
    }
    // Two new fields drawn in the portal.
    for (id, left) in [(21, 0.0), (22, 100.0)] {
        let mut f = field(&mut d, id, at(0.0, left, 20.0, left + 90.0));
        f.parent = Some(20);
        d.l().objects.push(f);
    }
    let objs = d.save();
    assert_eq!(kids(&objs, 20).len(), 2);
    // In: 1 into the portal, 2 into a panel; the tab order follows.
    d.put(1, Some(20), at(0.0, 200.0, 20.0, 290.0));
    d.put(2, Some(31), at(30.0, 10.0, 50.0, 110.0));
    let objs = d.save();
    assert!(kids(&objs, 20).contains(&1) && kids(&objs, 31).contains(&2));
    assert_eq!(objs.tab_order, [3, 4, 21, 22, 1, 2]);
    // From one container to the other, and both out with the portal gone.
    d.put(1, Some(31), at(60.0, 10.0, 80.0, 110.0));
    d.put(2, Some(20), at(0.0, 200.0, 20.0, 290.0));
    d.save();
    d.put(1, None, at(50.0, 20.0, 70.0, 120.0));
    d.put(2, None, at(100.0, 20.0, 120.0, 120.0));
    d.l().objects.retain(|o| ![20, 21, 22].contains(&o.id));
    let objs = d.save();
    assert_eq!(objs.tab_order, [1, 2, 3, 4]);
    // A member copied outside its portal has no portal bit.
    let mut d = fields();
    let p = portal(&mut d, 20, at(500.0, 0.0, 600.0, 300.0));
    d.l().objects.push(p);
    d.put(1, Some(20), at(0.0, 200.0, 20.0, 290.0));
    d.save();
    let mut copy = d.o(1).clone();
    (copy.id, copy.parent, copy.bounds) = (50, None, at(10.0, 10.0, 30.0, 110.0));
    d.front(copy);
    d.save();
}

/// Findings 378, 379: panels in the order given, the default front tab
/// written in 13.5 and read from it.
#[test]
fn panels_keep_their_order_and_front_tab() {
    let mut d = Doc::new();
    for (c, panel, n) in [
        (1, kind::TAB_PANEL, 3),
        (10, kind::SLIDE_PANEL, 3),
        (20, kind::BUTTON, 3),
    ] {
        let k = [kind::TAB_CONTROL, kind::SLIDE_CONTROL, kind::BUTTON_BAR][(c / 10) as usize];
        let top = c as f64 * 20.0;
        d.l().objects.push(LayoutObject {
            active_child: (c == 1).then_some(3),
            ..object(c, k, at(top, 0.0, top + 90.0, 300.0))
        });
        for i in 1..=n {
            let left = if c == 20 { i as f64 * 50.0 } else { 0.0 };
            d.l().objects.push(LayoutObject {
                parent: Some(c),
                tab: (c == 1).then_some((i as u32 * 60, 60)),
                text: (c == 1).then(|| format!("t{i}")),
                ..object(c + i, panel, at(0.0, left, 90.0, left + 50.0))
            });
        }
    }
    let objs = d.save();
    for c in [1, 10, 20] {
        assert_eq!(kids(&objs, c), [c + 1, c + 2, c + 3], "container {c}");
        let l = d.l();
        let listed = l.objects.iter().filter(|o| o.parent == Some(c.into()));
        let listed: Vec<u64> = listed.map(|o| o.id).collect();
        assert_eq!(listed, [1, 2, 3].map(|i| u64::from(c) + i), "container {c}");
    }
    assert_eq!(objs.front_panel(1), Some(3));
    assert_eq!(d.o(1).active_child, Some(3));
    // Tab Control Setup: another front tab.
    d.o(1).active_child = Some(4);
    let objs = d.save();
    let tab = objs.get(1).unwrap();
    assert_eq!(tab.kind, OBJ_TAB_CONTROL);
    assert_eq!(tab.record.block(13).unwrap().int(5), Some(4));
    assert_eq!(d.o(1).active_child, Some(4));
}

/// BaseCraft 0.1.4 and before listed a tab control's panels last to first,
/// their places (14.2) right: read in the order they are drawn in, and put
/// right when the tabs change.
#[test]
fn tabs_listed_backwards_are_read_by_their_place() {
    let mut d = Doc::new();
    let panel = |id: u64, x: u32| LayoutObject {
        parent: Some(1),
        tab: Some((x, 60)),
        text: Some(format!("t{id}")),
        ..object(id, kind::TAB_PANEL, at(0.0, 0.0, 90.0, 300.0))
    };
    let tabs = object(1, kind::TAB_CONTROL, at(20.0, 0.0, 110.0, 300.0));
    d.l().objects = vec![tabs, panel(4, 120), panel(3, 60), panel(2, 0)];
    assert_eq!(kids(&d.save(), 1), [4, 3, 2]);
    let of = |d: &mut Doc| -> Vec<u64> {
        (d.l().objects.iter())
            .filter(|o| o.parent.is_some())
            .map(|o| o.id)
            .collect()
    };
    assert_eq!(of(&mut d), [2, 3, 4]);
    let new = panel(5, 180);
    d.l().objects.push(new);
    assert_eq!(kids(&d.save(), 1), [2, 3, 4, 5]);
    assert_eq!(of(&mut d), [2, 3, 4, 5]);
}

/// Findings 381, 384, 413: repetitions shown, the field index, and a
/// centred object (no anchor), all new objects beside a prototype that
/// differs.
#[test]
fn a_new_object_is_stored_as_given() {
    let mut d = fields();
    let locked = d.o(1).options | 0x4;
    d.o(1).options = locked;
    d.save();
    let mut copy = field(&mut d, 5, at(400.0, 20.0, 480.0, 120.0));
    (copy.repetitions, copy.options) = (5, 0);
    d.front(copy);
    let objs = d.save();
    let o = objs.get(5).unwrap();
    assert_eq!(o.field.as_ref().unwrap().repetitions, Some(5));
    assert_eq!(o.flags, 0);
    d.o(5).repetitions = 2;
    // Specify Field.
    let to = d.l().table_occurrence;
    d.o(5).field = Some((to, 2, 1));
    let p = portal(&mut d, 20, at(500.0, 0.0, 600.0, 300.0));
    d.front(p);
    let objs = d.save();
    let field = objs.get(5).unwrap().field.unwrap();
    assert_eq!(field.repetitions, Some(2));
    let uses = |objs: &LayoutObjects, id: u32| -> Vec<(u32, Vec<u8>)> {
        let mine = objs.field_index.iter().filter(|e| e.object == id);
        mine.map(|e| (e.field, e.value.clone())).collect()
    };
    assert_eq!(uses(&objs, 5), [(2, vec![])]);
    assert_eq!(uses(&objs, 20), [(0, vec![9])]);
    // Portal Setup: a sort.
    use fmp12::graph::SortKey;
    use fmp12::scripts::SortOrder;
    d.o(20).portal_sort = vec![SortKey::new((to & 0xFFF) as u32, 1, SortOrder::Ascending)];
    let objs = d.save();
    assert_eq!(uses(&objs, 20), [(0, vec![9]), (1, vec![9])]);
    assert_eq!(objs.get(20).unwrap().sort.as_ref().unwrap().len(), 1);
}

/// Findings 385, 389, 759, 760: long texts and formulas, cut in the file
/// and read whole.
#[test]
fn long_formulas_are_cut_and_read_whole() {
    let mut d = Doc::new();
    let long = |n: usize| Some(text_literal_tokens(&"abcdefghij".repeat(n)));
    for n in [15, 30, 150, 800] {
        let t = text_literal_tokens(&"abcdefghij".repeat(n));
        assert_eq!(fmp12::calc::compiled(&t).unwrap(), t, "{n}");
        assert_eq!(
            Some(t),
            fmstore::containers::text_constant(&"abcdefghij".repeat(n))
        );
    }
    let mut o = object(1, kind::TEXT, at(0.0, 0.0, 20.0, 100.0));
    o.text = Some("x".into());
    o.hide = long(800);
    o.tooltip = long(150);
    o.acc_title = long(100);
    o.acc_help = long(99);
    o.conditions = vec![fmp12::layouts::Condition {
        calc: long(500),
        ..Default::default()
    }];
    d.l().objects.push(o.clone());
    d.save();
    let check = |d: &mut Doc, o: &LayoutObject| {
        let g = d.o(1);
        assert_eq!((&g.hide, &g.tooltip), (&o.hide, &o.tooltip));
        assert_eq!((&g.acc_title, &g.acc_help), (&o.acc_title, &o.acc_help));
        assert_eq!(g.conditions[0].calc, o.conditions[0].calc);
    };
    check(&mut d, &o);
    // Shorter, longer and none again: no slice stays.
    (o.hide, o.tooltip) = (long(1), long(700));
    let g = d.o(1);
    (g.hide, g.tooltip) = (o.hide.clone(), o.tooltip.clone());
    d.save();
    check(&mut d, &o);
    d.o(1).tooltip = None;
    d.save();
    assert_eq!(d.o(1).tooltip, None);
}

/// Finding 245: the executable form that cannot be derived is the file's
/// own, else the save is refused; the source form never takes its place.
#[test]
fn an_underivable_executable_form_is_never_the_source() {
    // CAL-42b §2.1, shape E: a plug-in's function, without parameters.
    let source = vec![0x1D, 0, 0, 0x15, 0x7F, 0x7F, 0, 1];
    assert!(fmp12::calc::compiled(&source).is_err());
    let exec = vec![0x1D, 0, 0, 0x15, 0x7F, 0x7F, 0, 1, 0, 0];
    let mut d = fields();
    let calc = fmstore::scripts::Calc {
        source: source.clone(),
        exec: exec.clone(),
    };
    let mut bytes = d.file.bytes().to_vec();
    let id = d.l().id;
    let storage = fmstore::update::Layout::default();
    let who = fmp12::save::AUTHOR;
    fmstore::layouts::set_object_hide(&mut bytes, id, 1, Some(&calc), who, storage).unwrap();
    d.reopen(bytes);
    // A copy of the object, the original deleted.
    let mut copy = d.o(1).clone();
    copy.id = 9;
    d.front(copy);
    d.l().objects.retain(|o| o.id != 1);
    let objs = d.save();
    assert_eq!(objs.get(9).unwrap().hide, Some(calc));
    // Deleted, saved, then back (undo): the file no longer has the form.
    let undo = d.l().objects.clone();
    d.l().objects.retain(|o| o.id != 9);
    d.save();
    d.l().objects = undo;
    let id = d.l().objects.iter().find(|o| o.hide.is_some()).unwrap().id;
    let objs = d.save();
    let back = objs.objects.iter().find_map(|o| o.hide.clone()).unwrap();
    assert_eq!(back.exec, exec, "object {id}");
    // Copied into another file, as a tooltip.
    let mut other = fields();
    other.o(1).tooltip = Some(source.clone());
    other.save();
    assert_eq!(other.o(1).tooltip.as_ref(), Some(&source));
    let id = d.l().objects.iter().find(|o| o.hide.is_some()).unwrap().id;
    // Another, unknown to the file.
    let mut other = source;
    other[7] = 2;
    d.o(id).hide = Some(other);
    assert!(save_layouts(&d.file, &d.ls).is_err());
}

/// Finding 440: bit 08 of 7.1 follows the stored placeholders, and `A0`
/// goes with the last layout calculation.
#[test]
fn text_options_follow_the_stored_text() {
    let mut d = Doc::new();
    for (id, t) in [(1, "N=<<v>>"), (2, "{{1015}}"), (3, "<<ƒ:1>>")] {
        let mut o = object(id, kind::TEXT, at(id as f64 * 30.0, 0.0, 20.0, 100.0));
        o.text = Some(t.into());
        if id == 3 {
            o.text_calcs = vec![text_literal_tokens("1")];
        }
        d.l().objects.push(o);
    }
    let objs = d.save();
    let flags = |objs: &LayoutObjects, id| {
        fmstore::layouts::text_flags(objs.get(id).unwrap()).unwrap() & !fmstore::layouts::TEXT_WRAP
    };
    assert_eq!([1, 2, 3].map(|i| flags(&objs, i)), [0, 8, 0xA8]);
    let o = d.o(3);
    (o.text, o.text_calcs, o.text_flags) = (Some("plain".into()), vec![], None);
    assert_eq!(flags(&d.save(), 3), 0);
}

/// Finding 435: the symbols' numbers are those of the `Get` codes.
#[test]
fn symbols_are_the_get_parameters() {
    for (n, _, en) in fmstore::merge::SYMBOLS {
        assert_eq!(fmp12::layouts::symbol_get(*n), Some(*en));
    }
    let all = (0..=255).filter(|c| fmp12::layouts::symbol_get(1000 + c).is_some());
    assert_eq!(all.count(), fmstore::merge::SYMBOLS.len());
}

/// Finding 552: an external file that is not read keeps its key in the
/// MD5 index when another container is added.
#[test]
fn the_md5_index_keeps_an_unread_files_key() {
    use fmp12::containers::{Stored, read, save_containers};
    use fmp12::schema::DataType;
    use fmp12::schema_edit::{Editor, FieldSpec, new_file};
    use std::collections::BTreeMap;
    let blank = File::from_bytes(new_file("T").unwrap()).unwrap();
    let mut ed = Editor::open(&blank).unwrap();
    let t = ed.table_id("T").unwrap();
    let f = ed
        .add_field(t, &FieldSpec::new("Pic", DataType::Container))
        .unwrap();
    let file = File::from_bytes(ed.finish().unwrap()).unwrap();
    let store = |file: &File, n: u32, given: BTreeMap<u32, Stored>| {
        let value = |id| fmstore::containers::Value::Entry(id).text();
        let records = (1..=n).map(|i| (i, BTreeMap::from([(f, value(i))])));
        let data = BTreeMap::from([(t, records.collect())]);
        let file = File::from_bytes(fmp12::save::save_records(file, &data).unwrap()).unwrap();
        File::from_bytes(save_containers(&file, &BTreeMap::from([(t, given)])).unwrap()).unwrap()
    };
    let hello = Stored::new_open("hello.txt", "hello.txt", "T/Pic/", b"Hello".to_vec());
    let key = hello.hash();
    let file = store(&file, 1, BTreeMap::from([(1, hello)]));
    let mut given = read(&file, t).unwrap();
    assert_eq!(
        (given[&1].uid, &given[&1].external_data),
        (Some(key), &None)
    );
    given.insert(2, Stored::new("two.txt", b"two".to_vec()));
    let file = store(&file, 2, given);
    let index: Vec<Vec<u8>> = (fmstore::tree::scan_items(file.bytes()).unwrap())
        .iter()
        .filter(|(k, _)| {
            let p = &k.full;
            p.len() == 5 && p[1] == [31] && p[2] == [1] && p[3] == [8]
        })
        .map(|(k, _)| k.full[4].clone())
        .collect();
    assert_eq!(index.len(), 2);
    assert!(index.contains(&key.to_vec()), "{index:02X?}");
}

/// LAY-02 §2.10: a portal moved takes its fields along in the tab order.
#[test]
fn a_moved_portal_takes_its_fields_along() {
    let mut d = fields();
    let p = portal(&mut d, 20, at(500.0, 0.0, 600.0, 300.0));
    d.l().objects.push(p);
    d.save();
    d.put(4, Some(20), at(0.0, 0.0, 20.0, 100.0));
    assert_eq!(d.save().tab_order, [1, 2, 3, 4]);
    d.o(20).bounds = at(70.0, 0.0, 170.0, 300.0);
    assert_eq!(d.save().tab_order, [1, 4, 2, 3]);
}
