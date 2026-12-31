//! LAY-04 v1.0 vectors (measurable part), on a new file built through the
//! API: layout `P`, our own theme, a field made bold, then saved as style
//! `St1` into the theme. Claris content (theme values, names, ids,
//! previews) is never used: the vectors that depend on it are checked for
//! structure only. `lay04_summary` prints them (`--nocapture`).
#![allow(clippy::panic)]

mod common;

use std::collections::BTreeMap;

use fmstore::header::Header;
use fmstore::layouts::{
    Block, Bounds, DISPLAY_EDIT, NewKind, OBJ_FLAGS, PROP_BOLD, Prop, SELECTED_AT_SAVE, Value,
    add_object, create_layout, field_record, read_layouts, read_objects, set_layout_theme,
    text_record,
};
use fmstore::scripts::FieldRef;
use fmstore::stream::FullKey;
use fmstore::tables::Author;
use fmstore::text::decode_text;
use fmstore::themes::{
    BASECRAFT_ID, BASECRAFT_NAME, CLASS_FIELD, CUSTOM_ID_PREFIX, ObjectStyle, PROP_FONT,
    PROP_ROTATION, Theme, add_theme, basecraft_theme, ensure_font, object_style, read_fonts,
    read_theme_catalogue, save_style_to_theme, set_local_bold, style_names, write_theme,
};
use fmstore::tree::{ItemKey, build_items, scan_items};
use fmstore::update::Layout;

fn st() -> Layout {
    Layout::default()
}

type R = Result<(), String>;

const WHO: Author<'static> = Author {
    user: "user1ab",
    account: "Admin",
};
const D1: u32 = 1_065_089;

fn e<T, E: std::fmt::Debug>(r: Result<T, E>) -> Result<T, String> {
    r.map_err(|e| format!("{e:?}"))
}

fn hex(s: &str) -> Vec<u8> {
    let h: String = s.split_whitespace().collect();
    (0..h.len() / 2)
        .map(|i| u8::from_str_radix(&h[2 * i..2 * i + 2], 16).unwrap_or(0))
        .collect()
}

fn x(b: &[u8]) -> String {
    b.iter().map(|b| format!("{b:02X}")).collect()
}

fn check(ok: bool, what: impl FnOnce() -> String) -> R {
    if ok { Ok(()) } else { Err(what()) }
}

fn all(f: &[u8]) -> Result<BTreeMap<ItemKey, Vec<u8>>, String> {
    Ok(e(scan_items(f))?.into_iter().collect())
}

fn val(f: &[u8], path: &[&[u8]]) -> Result<Option<Vec<u8>>, String> {
    let k: FullKey = path.iter().map(|s| s.to_vec()).collect();
    Ok(all(f)?.get(&ItemKey::value(k)).cloned())
}

/// The file, layout `P` and its field object.
fn built() -> Result<(Vec<u8>, u32, u32), String> {
    let mut f = e(build_items(Header::new(0x1000), &[], st()))?;
    let id = e(create_layout(
        &mut f,
        "P",
        D1,
        NewKind::Form,
        true,
        None,
        WHO,
        st(),
    ))?;
    let b = Bounds {
        top: 120.0,
        left: 20.0,
        bottom: 140.0,
        right: 200.0,
    };
    let fr = FieldRef {
        occurrence: D1,
        field: 6,
    };
    let o = e(add_object(
        &mut f,
        id,
        field_record(b, fr, DISPLAY_EDIT, None),
        fmstore::layouts::Place::Auto,
        WHO,
        st(),
    ))?;
    Ok((f, id, o))
}

fn bold() -> Result<(Vec<u8>, u32, u32), String> {
    let (mut f, l, o) = built()?;
    e(set_local_bold(
        &mut f,
        l,
        o,
        Some(("Arial", "Arial-BoldMT")),
        WHO,
        st(),
    ))?;
    Ok((f, l, o))
}

fn saved() -> Result<(Vec<u8>, u32, u32, String), String> {
    let (mut f, l, o) = bold()?;
    let id = e(save_style_to_theme(&mut f, l, o, "St1", WHO, st()))?;
    Ok((f, l, o, id))
}

/// T01: a new layout points at theme 1 (`0101`); after `set_layout_theme`
/// to a second theme, `0B` = `0102`.
fn t01() -> R {
    let (mut f, l, _) = built()?;
    check(
        val(&f, &[&[4], &[5], &[l as u8], &[0x0B]])? == Some(hex("0101")),
        || "0B not 0101".into(),
    )?;
    let mut other = basecraft_theme();
    other.name = "Second".into();
    other.internal_id = "org.basecraft.theme.second".into();
    let t2 = e(add_theme(&mut f, &other, WHO, st()))?;
    e(set_layout_theme(&mut f, l, t2, WHO, st()))?;
    let got = val(&f, &[&[4], &[5], &[l as u8], &[0x0B]])?;
    check(t2 == 2 && got == Some(hex("0102")), || {
        format!("{t2}: {:?}", got.as_deref().map(x))
    })?;
    let th = e(read_layouts(&f))?.get(&l).and_then(|l| l.theme);
    check(th == Some(2), || format!("reader {th:?}"))
}

/// T02: `0A` is XOR-5A text (the spec's bytes decode; ours encode alike).
fn t02() -> R {
    let spec = e(decode_text(&hex("093F283F3334")))?;
    check(spec.len() == 6 && spec.is_ascii(), || spec.clone())?;
    let (f, _, _) = built()?;
    let got = val(&f, &[&[6], &[5], &[1], &[0x0A]])?.unwrap_or_default();
    let want: Vec<u8> = BASECRAFT_NAME.bytes().map(|b| b ^ 0x5A).collect();
    check(got == want, || x(&got))?;
    let t = e(read_theme_catalogue(&f))?;
    check(
        t.len() == 1 && t[&1].name == BASECRAFT_NAME && t[&1].internal_id == BASECRAFT_ID,
        || format!("{t:?}"),
    )
}

/// T03: the default field 5 of a new field object.
fn t03() -> R {
    let (f, l, o) = built()?;
    let obj = e(read_objects(&f, l))?;
    let r = obj.get(o).ok_or("no object")?;
    let five = x(r.record.bytes(5).unwrap_or_default());
    // {1: {1: {1: 1, 2: 1, 3: {1: {1: 613, 3: 0}}}}, 3: 61}
    let want = "0A0F0A0D080110011A070A0508E5041800183D";
    check(five == want, || format!("{five}, want {want}"))?;
    let s = object_style(r).ok_or("no style")?;
    check(s == ObjectStyle::default_for(CLASS_FIELD), || {
        format!("{s:?}")
    })
}

/// T04: bold = 64 (font id), 65 = 2, 613 = 0, in that order, and the flag.
fn t04() -> R {
    let (f, l, o) = bold()?;
    let obj = e(read_objects(&f, l))?;
    let r = obj.get(o).ok_or("no object")?;
    let s = object_style(r).ok_or("no style")?;
    let font = e(read_fonts(&f))?
        .values()
        .find(|f| f.face.as_deref() == Some("Arial-BoldMT"))
        .map(|f| f.id)
        .ok_or("no font")?;
    let keys: Vec<u64> = s.local.keys().copied().collect();
    check(keys == [PROP_FONT, PROP_BOLD, PROP_ROTATION], || {
        format!("{keys:?}")
    })?;
    check(
        s.local[&PROP_FONT] == Prop::Int(u64::from(font))
            && s.local[&PROP_BOLD] == Prop::Int(2)
            && s.local[&PROP_ROTATION] == Prop::Int(0),
        || format!("{s:?}"),
    )?;
    // LAY-06 v1.7: bit 00400000 marks the objects selected at saving, not
    // local properties: the flags are kept as read.
    check(r.flags == OBJ_FLAGS, || format!("{:#X}", r.flags))
}

/// T08 (v1.1): a text made bold, not selected at saving (`30000000`):
/// the same three local properties, and its flags stay without
/// `00400000`; a local override does not set the bit.
fn t08() -> R {
    let (mut f, l, _) = built()?;
    let mut rec = text_record(Bounds {
        top: 160.0,
        left: 20.0,
        bottom: 180.0,
        right: 81.0,
    });
    rec.set(3, Value::Int(OBJ_FLAGS & !SELECTED_AT_SAVE));
    let o = e(add_object(
        &mut f,
        l,
        rec,
        fmstore::layouts::Place::Auto,
        WHO,
        st(),
    ))?;
    e(set_local_bold(
        &mut f,
        l,
        o,
        Some(("Arial", "Arial-BoldMT")),
        WHO,
        st(),
    ))?;
    let obj = e(read_objects(&f, l))?;
    let r = obj.get(o).ok_or("no object")?;
    let s = object_style(r).ok_or("no style")?;
    let keys: Vec<u64> = s.local.keys().copied().collect();
    check(keys == [PROP_FONT, PROP_BOLD, PROP_ROTATION], || {
        format!("{keys:?}")
    })?;
    check(r.flags == 0x3000_0000, || format!("{:#X}", r.flags))
}

/// T05: the font entry `Arial` / `Arial-BoldMT` / `0100`, 2-byte key.
fn t05() -> R {
    let (mut f, _, _) = bold()?;
    let fonts = e(read_fonts(&f))?;
    let a = fonts.values().next().ok_or("no font")?;
    check(
        a.name == "Arial"
            && a.face.as_deref() == Some("Arial-BoldMT")
            && a.kind == Some(hex("0100")),
        || format!("{a:?}"),
    )?;
    let k = a.id.to_be_bytes();
    let raw = val(&f, &[&[0x19], &[5], &k, &[0x10]])?;
    check(raw == Some(b"Arial".map(|b| b ^ 0x5A).to_vec()), || {
        format!("{raw:?}")
    })?;
    // ensure_font is idempotent, a new face gets the next id.
    let again = e(ensure_font(&mut f, "Arial", Some("Arial-BoldMT"), st()))?;
    let next = e(ensure_font(&mut f, "Arial", Some("ArialMT"), st()))?;
    check(again == a.id && next == a.id + 1, || {
        format!("{again} {next}")
    })
}

/// T06: after saving `St1`: 5.2 = `FM-` GUID, 5.4 = `St1` twice, local
/// properties gone (613 only), flags kept (LAY-06 v1.7).
fn t06() -> R {
    let (f, l, o, id) = saved()?;
    let obj = e(read_objects(&f, l))?;
    let r = obj.get(o).ok_or("no object")?;
    let s = object_style(r).ok_or("no style")?;
    let g = id.strip_prefix("FM-").unwrap_or_default();
    let shape: Vec<usize> = g.split('-').map(str::len).collect();
    check(
        shape == [8, 4, 4, 4, 12]
            && g.chars()
                .all(|c| c == '-' || c.is_ascii_hexdigit() && !c.is_lowercase()),
        || id.clone(),
    )?;
    check(
        s.custom.as_deref() == Some(id.as_str()) && s.name.as_deref() == Some("St1"),
        || format!("{s:?}"),
    )?;
    let fives = r.record.block(5).ok_or("no 5")?;
    check(fives.all(4).count() == 2, || "5.4 not twice".into())?;
    check(fives.bytes(2) == Some(id.as_bytes()), || {
        "5.2 not ASCII".into()
    })?;
    check(s.local.keys().eq([&PROP_ROTATION]), || {
        format!("{:?}", s.local)
    })?;
    check(r.flags == OBJ_FLAGS, || format!("{:#X}", r.flags))
}

/// T07: the theme becomes file-personal: new `10`, `18` = the old id, `19`
/// = `00000006`; id and `0A` unchanged; the style is in `16`.
fn t07() -> R {
    let (mut f, l, o, id) = saved()?;
    let t = e(read_theme_catalogue(&f))?;
    let th = t.get(&1).ok_or("no theme 1")?;
    check(
        th.internal_id.starts_with(CUSTOM_ID_PREFIX)
            && th.previous_id.as_deref() == Some(BASECRAFT_ID)
            && th.k19 == Some(hex("00000006"))
            && th.name == BASECRAFT_NAME
            && th.personal(),
        || format!("{th:?}"),
    )?;
    let named = |t: &Theme| -> Vec<Block> {
        let top = Block::decode(&t.style).unwrap_or_default();
        let bytes = |v: &Value| match v {
            Value::Bytes(b) => Block::decode(b),
            _ => None,
        };
        top.all(2).filter_map(bytes).collect()
    };
    let styles = named(th);
    let found = styles
        .iter()
        .find(|s| s.bytes(1) == Some(id.as_bytes()))
        .ok_or("no St1")?;
    // The look is in the style's override blocks, as an object's 5.1.
    let five = Block(vec![(1, found.get(2).cloned().ok_or("no rules")?)]);
    let five = Block(vec![(5, Value::Bytes(five.encode()))]);
    let look = ObjectStyle::of(&five).ok_or("rules")?;
    check(
        style_names(&th.metadata).get(&id).map(String::as_str) == Some("St1")
            && found.int(3) == Some(CLASS_FIELD)
            && look.local.get(&PROP_BOLD) == Some(&Prop::Int(2))
            && look.local.contains_key(&PROP_FONT),
        || format!("{found:?}"),
    )?;
    // The layout still points at theme 1.
    check(
        val(&f, &[&[4], &[5], &[l as u8], &[0x0B]])? == Some(hex("0101")),
        || "layout theme".into(),
    )?;
    // A second save keeps the personal id.
    let first = th.internal_id.clone();
    e(set_local_bold(
        &mut f,
        l,
        o,
        Some(("Arial", "Arial-BoldMT")),
        WHO,
        st(),
    ))?;
    e(save_style_to_theme(&mut f, l, o, "St2", WHO, st()))?;
    let t2 = e(read_theme_catalogue(&f))?;
    let th2 = &t2[&1];
    check(
        th2.internal_id == first && named(th2).len() == styles.len() + 1,
        || format!("{th2:?}"),
    )
}

/// Round trips: every catalogue re-read and rewritten unchanged; a theme
/// with a preview whose `PNGf` spans several parts.
fn round_trip() -> R {
    let (mut f, _, _, _) = saved()?;
    let before = all(&f)?;
    let themes = e(read_theme_catalogue(&f))?;
    for t in themes.values() {
        e(write_theme(&mut f, t, WHO, st()))?;
    }
    check(e(read_theme_catalogue(&f))? == themes, || "themes".into())?;
    let fonts = e(read_fonts(&f))?;
    for v in fonts.values() {
        e(ensure_font(&mut f, &v.name, v.face.as_deref(), st()))?;
    }
    check(e(read_fonts(&f))? == fonts, || "fonts".into())?;
    let after = all(&f)?;
    let changed: Vec<_> = before
        .iter()
        .filter(|(k, v)| after.get(k) != Some(v))
        .map(|(k, _)| k.full.iter().map(|s| x(s)).collect::<Vec<_>>().join("/"))
        .filter(|k| !k.contains("/FC"))
        .collect();
    check(changed.is_empty(), || format!("changed {changed:?}"))?;
    let mut t: Theme = basecraft_theme();
    t.internal_id = "org.basecraft.theme.preview".into();
    t.preview
        .insert(*b"PNGf", (0..2500u32).map(|i| i as u8).collect());
    t.preview.insert(*b"SIZE", hex("00100010"));
    let id = e(add_theme(&mut f, &t, WHO, st()))?;
    let back = e(read_theme_catalogue(&f))?.remove(&id).ok_or("no theme")?;
    check(back == Theme { id, ..t }, || format!("{back:?}"))?;
    let parts = val(&f, &[&[6], &[5], &[id as u8], &[0x0E], b"PNGf", &[0]])?;
    check(parts == Some(hex("000009C4")), || format!("{parts:?}"))?;
    let three = val(&f, &[&[6], &[5], &[id as u8], &[0x0E], b"PNGf", &[3]])?;
    check(three.map(|v| v.len()) == Some(500), || "PNGf parts".into())
}

type Vector = (&'static str, fn() -> R);

const LAY04: [Vector; 9] = [
    ("T01", t01),
    ("T02", t02),
    ("T03", t03),
    ("T04", t04),
    ("T05", t05),
    ("T06", t06),
    ("T07", t07),
    ("T08", t08),
    ("round trip", round_trip),
];

#[test]
fn lay04_summary() {
    let mut t = common::Tally::default();
    for (id, f) in LAY04 {
        let r = f();
        t.check(id, r.is_ok(), || r.err().unwrap_or_default());
    }
    if let Ok((f, l, o, _)) = saved() {
        let th = read_theme_catalogue(&f).unwrap_or_default();
        let fonts = read_fonts(&f).unwrap_or_default();
        for t in th.values() {
            println!(
                "  theme {}: {} / {} / {} / 16 = {} bytes, 17 = {} bytes, styles {}",
                t.id,
                t.name,
                t.family,
                t.internal_id,
                t.style.len(),
                t.metadata.len(),
                style_names(&t.metadata).len()
            );
        }
        for v in fonts.values() {
            println!("  font {:04X}: {} / {:?}", v.id, v.name, v.face);
        }
        if let Ok(objs) = read_objects(&f, l)
            && let Some(s) = objs.get(o).and_then(object_style)
        {
            println!("  object {o}: {s:?}");
        }
    }
    t.skip(
        "T02 `Serein`, theme style values, ids, families, previews: Claris content, structure only",
    );
    t.skip("font 7 (T04/T05): the id is the next free one in our catalogue");
    t.report("LAY-04");
}
