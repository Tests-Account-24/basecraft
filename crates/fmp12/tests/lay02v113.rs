//! LAY-02 v1.13 §2.11 (X20–X30): the Inspector's *Données* options of a
//! field object, set on a field placed with the defaults (8.1 = 32, 8.4 = 0,
//! 8.7 = 1), written by `fmp12::save::save_layouts` and read back with
//! `fmstore`'s reader; then a written file read and written again keeps
//! its bytes.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use fmp12::layouts::{Bounds, Layout, LayoutObject, field_flags as ff};
use fmstore::layouts::{FieldEntry, INPUT_METHODS, KEYBOARDS, Object, read_objects};

const BLANK: &[u8] = include_bytes!("../assets/blank.fmp12");
const ID: u64 = 900;

struct NoNames;
impl fmp12::calc::Resolve for NoNames {
    fn occurrences(&self) -> Vec<(u32, String)> {
        Vec::new()
    }
    fn fields(&self, _: u32) -> Vec<(u32, String)> {
        Vec::new()
    }
}

/// The blank file with field object [`ID`] placed with the defaults on
/// its first layout with parts: (file bytes, layouts, layout index).
fn placed() -> (Vec<u8>, Vec<Layout>, usize) {
    let file = fmp12::File::from_bytes(BLANK.to_vec()).unwrap();
    let mut ls = fmp12::layouts::layouts(&file).unwrap();
    let i = ls
        .iter()
        .position(|l| l.is_layout() && !l.parts.is_empty())
        .unwrap();
    let l = &mut ls[i];
    let top = l
        .parts
        .iter()
        .find(|p| p.kind == 4)
        .unwrap_or(&l.parts[0])
        .top
        + 4.0;
    l.objects.insert(
        0,
        LayoutObject {
            id: ID,
            kind: 1,
            bounds: Bounds {
                top,
                left: 300.0,
                bottom: top + 22.0,
                right: 420.0,
            },
            style_raw: fmp12::theme::with_object_type(&[], 61),
            field: Some((l.table_occurrence, 1, 1)),
            field_flags: ff::FO_DEFAULT,
            input_method: Some(0),
            keyboard: Some(1),
            ..Default::default()
        },
    );
    let bytes = fmp12::save::save_layouts(&file, &ls).unwrap();
    let file = fmp12::File::from_bytes(bytes.clone()).unwrap();
    let ls = fmp12::layouts::layouts(&file).unwrap();
    (bytes, ls, i)
}

/// The field as stored after `change`, with the record's field 3.
fn stored(change: impl FnOnce(&mut LayoutObject)) -> (Object, Object) {
    let (bytes, mut ls, i) = placed();
    let lid = ls[i].id;
    let before = obj(&bytes, lid);
    change(ls[i].objects.iter_mut().find(|o| o.id == ID).unwrap());
    let file = fmp12::File::from_bytes(bytes).unwrap();
    let out = fmp12::save::save_layouts(&file, &ls).unwrap();
    (before, obj(&out, lid))
}

fn obj(bytes: &[u8], layout: u32) -> Object {
    read_objects(bytes, layout)
        .unwrap()
        .objects
        .into_iter()
        .find(|o| u64::from(o.id) == ID)
        .unwrap()
}

fn flags(o: &Object) -> u64 {
    o.field.unwrap().flags.unwrap()
}

#[test]
fn placed_with_the_defaults() {
    let (o, _) = stored(|_| {});
    let f = o.field.unwrap();
    assert_eq!(
        (f.flags, f.input_method, f.keyboard),
        (Some(32), Some(0), Some(1))
    );
    assert_eq!(o.style, Some(61));
}

#[test]
fn x20_vertical_scroll_bar() {
    let (_, o) = stored(|o| o.set_scroll_bar(true));
    assert_eq!((flags(&o), o.style), (288, Some(68)));
}

#[test]
fn x21_select_entire_contents() {
    let (_, o) = stored(|o| o.field_flags |= ff::FO_SELECT_ALL);
    assert_eq!(flags(&o), 34);
}

#[test]
fn x22_go_to_next_object() {
    let (_, o) = stored(|o| o.field_flags &= !ff::FO_NEXT_TAB);
    assert_eq!(flags(&o), 0);
    let (_, o) = stored(|o| o.field_flags |= ff::FO_NEXT_RETURN);
    assert_eq!(flags(&o), 96);
    let (_, o) = stored(|o| o.field_flags |= ff::FO_NEXT_ENTER);
    assert_eq!(flags(&o), 160);
}

#[test]
fn x23_quick_find_off() {
    let (_, o) = stored(|o| o.field_flags |= ff::NO_QUICK_FIND);
    assert_eq!(flags(&o), 32800);
}

#[test]
fn x24_no_visual_spell_check() {
    let (_, o) = stored(|o| o.field_flags |= ff::FO_NO_SPELL);
    assert_eq!(flags(&o), 8224);
}

#[test]
fn x25_x26_field_entry() {
    let choices = [
        FieldEntry::Selectable,
        FieldEntry::ViewOnly,
        FieldEntry::Calculated,
    ];
    for (find, want) in [
        (false, [16_777_248, 36, 16_777_252]),
        (true, [33_554_464, 48, 33_554_480]),
    ] {
        for (e, w) in choices.into_iter().zip(want) {
            let (_, o) = stored(|o| o.field_flags = e.store(o.field_flags, find));
            assert_eq!(flags(&o), w, "{e:?} find {find}");
            assert_eq!(FieldEntry::of(w, find), e);
            assert_eq!(FieldEntry::of(w, !find), FieldEntry::Editable);
        }
    }
    assert_eq!(FieldEntry::Calculated.store(16_777_252, false), 16_777_252);
    assert_eq!(FieldEntry::Editable.store(16_777_252, false), 32);
}

#[test]
fn x27_input_method() {
    let want = [128, 130, 131, 132, 133, 134, 135];
    assert_eq!(INPUT_METHODS[0], (0, "Automatique"));
    for (&(v, _), w) in INPUT_METHODS[1..].iter().zip(want) {
        let (_, o) = stored(|o| o.input_method = Some(v));
        let f = o.field.unwrap();
        assert_eq!((f.input_method, f.flags), (Some(w), Some(32)));
    }
}

#[test]
fn x28_touch_keyboard() {
    assert_eq!(KEYBOARDS[0], (1, "Type de données par défaut"));
    for (&(v, _), w) in KEYBOARDS[1..].iter().zip(2..=8) {
        let (_, o) = stored(|o| o.keyboard = Some(v));
        let f = o.field.unwrap();
        assert_eq!((f.keyboard, f.flags), (Some(w), Some(32)));
    }
}

#[test]
fn x29_placeholder() {
    let ph = fmp12::calc::compile("\"ph\"", 0, &NoNames).unwrap().tokens;
    let (_, o) = stored(|o| o.set_placeholder(Some(ph)));
    assert_eq!(flags(&o), 131_104);
    let c = o.placeholder.unwrap();
    let want = [0x13, 0x02, 0x2A, 0x32, 0x00];
    assert_eq!(
        (c.source.as_slice(), c.exec.as_slice()),
        (&want[..], &want[..])
    );
}

#[test]
fn x30_hide_apply_in_find_mode() {
    let (before, o) = stored(|o| o.options |= fmp12::layouts::HIDE_IN_FIND);
    assert_eq!(o.flags, before.flags | 0x100);
    assert_eq!(flags(&o), 32);
}

/// Every option set, saved; the file reopened and saved again unchanged
/// keeps its bytes, and the options read back the same.
#[test]
fn round_trip_keeps_the_bytes() {
    let ph = fmp12::calc::compile("\"ph\"", 0, &NoNames).unwrap().tokens;
    let (bytes, mut ls, i) = placed();
    let o = ls[i].objects.iter_mut().find(|o| o.id == ID).unwrap();
    o.set_scroll_bar(true);
    o.set_placeholder(Some(ph));
    o.field_flags |= ff::FO_SELECT_ALL | ff::FO_NEXT_RETURN | ff::FO_NO_SPELL;
    o.field_flags = FieldEntry::ViewOnly.store(o.field_flags, true);
    o.input_method = Some(133);
    o.keyboard = Some(6);
    o.options |= fmp12::layouts::HIDE_IN_FIND;
    let lid = ls[i].id;
    let file = fmp12::File::from_bytes(bytes).unwrap();
    let once = fmp12::save::save_layouts(&file, &ls).unwrap();
    let file = fmp12::File::from_bytes(once.clone()).unwrap();
    let read = fmp12::layouts::layouts(&file).unwrap();
    let back = read[i].objects.iter().find(|o| o.id == ID).unwrap();
    let want = ls[i].objects.iter().find(|o| o.id == ID).unwrap();
    assert_eq!(
        (back.field_flags, back.input_method, back.keyboard),
        (want.field_flags, Some(133), Some(6))
    );
    assert_eq!(back.placeholder, want.placeholder);
    assert_eq!(back.options & 0x100, 0x100);
    let twice = fmp12::save::save_layouts(&file, &read).unwrap();
    assert!(once == twice, "a second save changed the file");
    let o = obj(&twice, lid);
    assert_eq!(
        flags(&o),
        32 | 0x100 | 0x2 | 0x40 | 0x2000 | 0x2_0000 | 0x10
    );
    assert_eq!(o.style, Some(68));
}

/// LAY-02 v1.19 §2.11 (X47): *Défini par calcul* in Browse mode with
/// `$$e = 1`: 8.1 = `0x1000024`, the calculation at `05/<id>/92` in its
/// two stored forms; read back, and saved again unchanged.
#[test]
fn x47_entry_by_calculation() {
    let e = fmp12::calc::compile("$$e = 1", 0, &NoNames).unwrap().tokens;
    let (_, o) = stored(|o| {
        o.field_flags = FieldEntry::Calculated.store(o.field_flags, false);
        o.entry_calc = Some(e.clone());
    });
    assert_eq!(flags(&o), 0x100_0024);
    let c = o.entry_calc.unwrap();
    let var = [0x1A, 0x03, 0x7E, 0x7E, 0x3F];
    assert!(c.source.starts_with(&var), "{:02X?}", c.source);
    assert!(c.exec.starts_with(&[0x44]), "{:02X?}", c.exec);
    assert!(c.exec[1..].starts_with(&var), "{:02X?}", c.exec);

    let (bytes, mut ls, i) = placed();
    let x = ls[i].objects.iter_mut().find(|o| o.id == ID).unwrap();
    x.field_flags = FieldEntry::Calculated.store(x.field_flags, false);
    x.entry_calc = Some(e.clone());
    let file = fmp12::File::from_bytes(bytes).unwrap();
    let once = fmp12::save::save_layouts(&file, &ls).unwrap();
    let file = fmp12::File::from_bytes(once.clone()).unwrap();
    let read = fmp12::layouts::layouts(&file).unwrap();
    let back = read[i].objects.iter().find(|o| o.id == ID).unwrap();
    assert_eq!(back.entry_calc.as_deref(), Some(&e[..]));
    assert_eq!(back.field_flags, 0x100_0024);
    let twice = fmp12::save::save_layouts(&file, &read).unwrap();
    assert!(once == twice, "a second save changed the file");
}
