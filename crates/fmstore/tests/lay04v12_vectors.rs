//! LAY-04 v1.2 vectors T09–T17 (§2.6 object states and parts, §2.7 the
//! style and theme menus), on a new file built through the API: objects
//! pasted as clipboard XML with one `LocalCSS` rule each, then copied
//! back; the overrides removed; a theme saved as a new one and renamed.
//! `lay04v12_summary` prints the tally (`--nocapture`).
#![allow(clippy::panic)]

mod common;

use std::collections::BTreeMap;

use fmstore::clipboard::{Selection, Target, copy, paste};
use fmstore::header::Header;
use fmstore::layouts::{NewKind, PROP_FILL, PROP_TEXT_COLOR, Prop, create_layout, read_objects};
use fmstore::stream::FullKey;
use fmstore::tables::Author;
use fmstore::themes::{
    CUSTOM_FAMILY, CUSTOM_ID_PREFIX, ObjectStyle, PROP_ROTATION, new_style_id, object_style,
    read_theme_catalogue, rename_theme, save_as_new_theme, without_local,
};
use fmstore::tree::{ItemKey, build_items, scan_items};
use fmstore::update::Layout;

type R = Result<(), String>;

const WHO: Author<'static> = Author {
    user: "user1ab",
    account: "Admin",
};
const D1: u32 = 1_065_089;
const RED: Prop = Prop::Color([1.0, 0.0, 0.0, 1.0]);

fn st() -> Layout {
    Layout::default()
}

fn e<T, E: std::fmt::Debug>(r: Result<T, E>) -> Result<T, String> {
    r.map_err(|e| format!("{e:?}"))
}

fn check(ok: bool, what: impl FnOnce() -> String) -> R {
    if ok { Ok(()) } else { Err(what()) }
}

fn x(b: &[u8]) -> String {
    b.iter().map(|b| format!("{b:02X}")).collect()
}

fn all(f: &[u8]) -> Result<BTreeMap<ItemKey, Vec<u8>>, String> {
    Ok(e(scan_items(f))?.into_iter().collect())
}

fn val(f: &[u8], path: &[&[u8]]) -> Result<Option<Vec<u8>>, String> {
    let k: FullKey = path.iter().map(|s| s.to_vec()).collect();
    Ok(all(f)?.get(&ItemKey::value(k)).cloned())
}

/// A new file with layouts `fnd`, `PP` and `CP` (all on theme 1).
fn file() -> Result<(Vec<u8>, [u32; 3]), String> {
    let mut f = e(build_items(Header::new(0x1000), &[], st()))?;
    let mut ids = [0; 3];
    for (i, n) in ["fnd", "PP", "CP"].iter().enumerate() {
        ids[i] = e(create_layout(
            &mut f,
            n,
            D1,
            NewKind::Form,
            true,
            None,
            WHO,
            st(),
        ))?;
    }
    Ok((f, ids))
}

/// A rectangle pasted on `layout` with `css` as its `LocalCSS`.
fn pasted(f: &mut Vec<u8>, layout: u32, css: &str) -> Result<u32, String> {
    let xml = format!(
        "<fmxmlsnippet type=\"LayoutObjectList\"><Layout><Object type=\"Rectangle\" key=\"1\" LabelKey=\"0\" flags=\"0\" rotation=\"0\"><Bounds top=\"10\" left=\"10\" bottom=\"40\" right=\"90\"/><LocalCSS type=\"ObjectCustomStyle\" name=\"\" displayName=\"\"><![CDATA[{css}]]></LocalCSS></Object></Layout></fmxmlsnippet>"
    );
    let p = e(paste(f, &xml, Target::Layout(layout), None, WHO, st()))?;
    p.created
        .first()
        .map(|c| c.1)
        .ok_or("nothing pasted".into())
}

fn style_of(f: &[u8], layout: u32, o: u32) -> Result<ObjectStyle, String> {
    let objs = e(read_objects(f, layout))?;
    objs.get(o).and_then(object_style).ok_or("no style".into())
}

/// The `LocalCSS` text of object `o` copied to the clipboard.
fn copied_css(f: &[u8], layout: u32, o: u32) -> Result<String, String> {
    let ids = [o];
    let sel = Selection::LayoutObjects { layout, ids: &ids };
    let (_, xml) = e(copy(f, sel, None))?.ok_or("nothing copied")?;
    Ok(xml
        .split("<![CDATA[")
        .filter(|s| s.starts_with("self:"))
        .filter_map(|s| s.split("]]>").next())
        .collect())
}

/// One CSS rule as BaseCraft writes it.
fn rule(state: &str, part: &str, decl: &str) -> String {
    format!("self:{state} .{part}\n{{\n\t{decl};\n}}\n")
}

/// Pastes `css`, checks the blocks against `want` ((1, 1) holds 613 too)
/// and that copying gives `css` back.
fn blocks(css: &str, want: &[((u64, u64), u64)]) -> R {
    let (mut f, [l, ..]) = file()?;
    let o = pasted(&mut f, l, css)?;
    let s = style_of(&f, l, o)?;
    let mut local = BTreeMap::from([(PROP_ROTATION, Prop::Int(0))]);
    let mut states: BTreeMap<(u64, u64), BTreeMap<u64, Prop>> = BTreeMap::new();
    for &(at, p) in want {
        match at {
            (1, 1) => local.insert(p, RED),
            _ => states.entry(at).or_default().insert(p, RED),
        };
    }
    check(s.local == local && s.states == states, || format!("{s:?}"))?;
    let back = copied_css(&f, l, o)?;
    check(back == css, || format!("copied {back:?}, pasted {css:?}"))
}

const R100: &str = "rgba(100%,0%,0%,1)";

/// T09: `self:normal .self { background-color }` is block (1, 1) with
/// `{7: red}` and `{613: 0}`.
fn t09() -> R {
    blocks(
        &rule("normal", "self", &format!("background-color: {R100}")),
        &[((1, 1), PROP_FILL)],
    )?;
    // The named colour reads the same.
    let (mut f, [l, ..]) = file()?;
    let o = pasted(&mut f, l, "self:normal .self { background-color: red; }")?;
    let s = style_of(&f, l, o)?;
    check(s.local.get(&PROP_FILL) == Some(&RED), || format!("{s:?}"))
}

/// T10: hover, pressed and focus fills are blocks (1, 2), (1, 3), (1, 4).
fn t10() -> R {
    for (state, n) in [("hover", 2), ("pressed", 3), ("focus", 4)] {
        blocks(
            &rule(state, "self", &format!("background-color: {R100}")),
            &[((1, n), PROP_FILL)],
        )?;
    }
    Ok(())
}

/// T11: `self:placeholder .self { color }` is block (1, 18) with `{70}`.
fn t11() -> R {
    blocks(
        &rule("placeholder", "self", &format!("color: {R100}")),
        &[((1, 18), PROP_TEXT_COLOR)],
    )
}

/// T12: parts 2, 3, 5, 6 in the normal state.
fn t12() -> R {
    for (part, n, p) in [
        ("inner_border", 2, "background-color"),
        ("text", 3, "color"),
        ("baseline", 5, "border-bottom-color"),
        ("repeat_border", 6, "border-top-color"),
    ] {
        let num = match p {
            "background-color" => PROP_FILL,
            "color" => PROP_TEXT_COLOR,
            "border-bottom-color" => 22,
            _ => 20,
        };
        blocks(
            &rule("normal", part, &format!("{p}: {R100}")),
            &[((n, 1), num)],
        )?;
    }
    Ok(())
}

/// T13: (2, 15) droptarget fill; (3, 2) hover text colour, stored as the
/// spec's two blocks.
fn t13() -> R {
    blocks(
        &rule(
            "droptarget",
            "inner_border",
            &format!("background-color: {R100}"),
        ),
        &[((2, 15), PROP_FILL)],
    )?;
    let css = rule("hover", "text", &format!("color: {R100}"));
    blocks(&css, &[((3, 2), PROP_TEXT_COLOR)])?;
    // {1: 1, 2: 1, 3: {{1: 613, 3: 0}}} and {1: 3, 2: 2, 3: {{1: 70, 5:
    // {1: 1.0, 2: 0.0, 3: 0.0, 4: 1.0}}}} in 5.1.
    let (mut f, [l, ..]) = file()?;
    let o = pasted(&mut f, l, &css)?;
    let raw = e(read_objects(&f, l))?
        .get(o)
        .and_then(|o| o.record.bytes(5).map(<[u8]>::to_vec))
        .unwrap_or_default();
    let one = "0A0D080110011A070A0508E5041800";
    let two = "0A20080310021A1A0A1808462A140D0000803F15000000001D00000000250000803F";
    let want = format!("0A31{one}{two}");
    check(x(&raw).starts_with(&want), || {
        format!("{}, want {want}…", x(&raw))
    })
}

/// T14: *Restaurer modif. dans Style* on an object with `self:hover
/// .text`: block (3, 2) removed, (1, 1) and 613 kept (a rotation too).
fn t14() -> R {
    let (mut f, [l, ..]) = file()?;
    let css = rule("hover", "text", &format!("color: {R100}"));
    let o = pasted(&mut f, l, &css)?;
    let mut s = style_of(&f, l, o)?;
    s.local.insert(PROP_ROTATION, Prop::Int(900));
    let raw = s.encode().encode();
    let back = ObjectStyle::of(&fmstore::layouts::Block(vec![(
        5,
        fmstore::layouts::Value::Bytes(without_local(&raw)),
    )]))
    .ok_or("unreadable")?;
    let want = ObjectStyle {
        local: BTreeMap::from([(PROP_ROTATION, Prop::Int(900))]),
        states: BTreeMap::new(),
        ..s.clone()
    };
    check(back == want && !back.has_local(), || format!("{back:?}"))
}

/// T15: a theme style applied to an object with a fill override: 5.2 =
/// the style's key, 5.4 = its name, the fill block gone.
fn t15() -> R {
    let (mut f, [l, ..]) = file()?;
    let css = rule("normal", "self", &format!("background-color: {R100}"));
    let o = pasted(&mut f, l, &css)?;
    let mut s = style_of(&f, l, o)?;
    let key = new_style_id();
    s.custom = Some(key.clone());
    s.name = Some("St1".into());
    let raw = without_local(&s.encode().encode());
    let back = ObjectStyle::of(&fmstore::layouts::Block(vec![(
        5,
        fmstore::layouts::Value::Bytes(raw),
    )]))
    .ok_or("unreadable")?;
    check(
        back.custom.as_deref() == Some(key.as_str())
            && back.name.as_deref() == Some("St1")
            && back.local == BTreeMap::from([(PROP_ROTATION, Prop::Int(0))])
            && back.states.is_empty(),
        || format!("{back:?}"),
    )
}

/// T16: *Enreg. sous nv thème…* `ThX` from theme 1: entry `06/05/02`,
/// the header, and only layout `CP` switched.
fn t16() -> R {
    let (mut f, [fnd, pp, cp]) = file()?;
    let base = e(read_theme_catalogue(&f))?
        .remove(&1)
        .ok_or("no theme 1")?;
    let id = e(save_as_new_theme(&mut f, 1, "ThX", WHO, st()))?;
    e(fmstore::layouts::set_layout_theme(
        &mut f,
        cp,
        id,
        WHO,
        st(),
    ))?;
    let t = e(read_theme_catalogue(&f))?.remove(&id).ok_or("no ThX")?;
    check(
        id == 2
            && t.name == "ThX"
            && t.family == CUSTOM_FAMILY
            && t.internal_id.starts_with(CUSTOM_ID_PREFIX)
            && t.internal_id.len() == 63
            && t.previous_id.as_deref() == Some(base.internal_id.as_str())
            && t.k19 == base.k0b
            && t.k0f == Some(vec![0, 0, 0, 2])
            && t.style == base.style
            && t.metadata == base.metadata,
        || format!("{t:?}"),
    )?;
    let h00 = val(&f, &[&[6], &[1], &[0]])?;
    let h04 = val(&f, &[&[6], &[1], &[4]])?;
    check(
        h00 == Some(vec![1, 2]) && h04 == Some(vec![0, 0, 0, 2]),
        || format!("{h00:?} {h04:?}"),
    )?;
    let index = all(&f)?
        .keys()
        .filter(|k| k.full.len() == 4 && k.full[..3] == [vec![6], vec![1], vec![1]])
        .count();
    check(index == 2, || format!("{index} index entries"))?;
    for (l, want) in [(fnd, 1u8), (pp, 1), (cp, 2)] {
        let got = val(&f, &[&[4], &[5], &[l as u8], &[0x0B]])?;
        check(got == Some(vec![1, want]), || {
            format!("layout {l}: {got:?}")
        })?;
    }
    // Theme 1 stays in the file, unchanged.
    let still = e(read_theme_catalogue(&f))?.remove(&1);
    check(still.as_ref() == Some(&base), || format!("{still:?}"))
}

/// T17: *Renommer thème…* `ThY`: only `0A` (and `FC`) change in the entry.
fn t17() -> R {
    let (mut f, _) = file()?;
    let id = e(save_as_new_theme(&mut f, 1, "ThX", WHO, st()))?;
    let under = |m: &BTreeMap<ItemKey, Vec<u8>>| -> BTreeMap<ItemKey, Vec<u8>> {
        m.iter()
            .filter(|(k, _)| k.full.starts_with(&[vec![6], vec![5], vec![id as u8]]))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect()
    };
    let before = under(&all(&f)?);
    e(rename_theme(&mut f, id, "ThY", WHO, st()))?;
    let after = under(&all(&f)?);
    let changed: Vec<Vec<u8>> = after
        .iter()
        .filter(|(k, v)| before.get(k) != Some(v))
        .map(|(k, _)| k.full[3..].concat())
        .collect();
    check(
        before.keys().eq(after.keys()) && changed == [vec![0x0A], vec![0xFC]],
        || format!("{changed:02X?}"),
    )?;
    let t = e(read_theme_catalogue(&f))?.remove(&id).ok_or("no ThY")?;
    check(t.name == "ThY" && t.previous_id.is_some(), || {
        format!("{t:?}")
    })
}

type Vector = (&'static str, fn() -> R);

const LAY04V12: [Vector; 9] = [
    ("T09", t09),
    ("T10", t10),
    ("T11", t11),
    ("T12", t12),
    ("T13", t13),
    ("T14", t14),
    ("T15", t15),
    ("T16", t16),
    ("T17", t17),
];

#[test]
fn lay04v12_summary() {
    let mut t = common::Tally::default();
    for (id, f) in LAY04V12 {
        let r = f();
        t.check(id, r.is_ok(), || r.err().unwrap_or_default());
    }
    t.skip("T15 the style key: a theme's own identifier (Claris content), ours here");
    t.report("LAY-04 v1.2");
}

/// LAY-08 v1.3 R40–R43: the shadows' text pasted and copied back the
/// same; an unticked shadow with the values it keeps, property 618 (v1.3.1
/// §2.8.1: field 19 = 1, not inset, the colour, four lengths in points);
/// two shadows or a broken one are left out.
#[test]
fn lay08_shadows() -> R {
    for (part, decl) in [
        ("self", "0pt 0pt 0pt 0pt rgba(0%,0%,0%,1)"),
        ("self", "5pt -5.5pt 10pt 0pt rgba(0%,0%,0%,0.5)"),
        ("inner_border", "inset 3pt 3pt 6pt 0pt rgba(0%,0%,0%,1)"),
        ("self", "none"),
    ] {
        let css = rule("normal", part, &format!("box-shadow: {decl}"));
        let (mut f, [l, ..]) = file()?;
        let o = pasted(&mut f, l, &css)?;
        let back = copied_css(&f, l, o)?;
        check(back == css, || format!("copied {back:?}, pasted {css:?}"))?;
    }
    let kept = "5pt 5pt 10pt 0pt rgba(0%,0%,0%,0.5)";
    let none = rule(
        "normal",
        "self",
        &format!("box-shadow: none;\n\t-fm-box-shadow-persist: {kept}"),
    );
    for (decls, want) in [
        (
            format!("box-shadow: none; -fm-box-shadow-persist: {kept};"),
            none.as_str(),
        ),
        (format!("box-shadow: {kept}, {kept};"), ""),
        ("box-shadow: 1pt NaNpt 0pt 0pt rgba(0%,0%,0%,1);".into(), ""),
    ] {
        let (mut f, [l, ..]) = file()?;
        let o = pasted(&mut f, l, &format!("self:normal .self {{ {decls} }}"))?;
        let back = copied_css(&f, l, o)?;
        check(back == want, || format!("{decls}: {back:?}"))?;
    }
    let (mut f, [l, ..]) = file()?;
    let css = rule("normal", "self", &format!("-fm-box-shadow-persist: {kept}"));
    let o = pasted(&mut f, l, &css)?;
    check(copied_css(&f, l, o)? == css, || "618 alone".into())?;
    let Some(Prop::Other(p)) = style_of(&f, l, o)?.local.get(&618).cloned() else {
        return Err("no 618".into());
    };
    let v = fmstore::layouts::Block::decode(&p)
        .and_then(|b| b.block(19))
        .ok_or("no field 19")?;
    check((v.int(1), v.int(2)) == (Some(1), Some(0)), || {
        format!("{v:?}")
    })?;
    let lengths = [4, 5, 6, 7].map(|n| v.block(n).map(|l| (l.float(1), l.int(2), l.int(3))));
    let pt = |x| Some((Some(x), Some(6), Some(0)));
    check(lengths == [pt(5.0), pt(5.0), pt(10.0), pt(0.0)], || {
        format!("{lengths:?}")
    })?;
    Ok(())
}

/// A style taken off an object whose theme or named style has it (65 = 1,
/// 67 = 1, 505 = 0) is copied and pasted too, or it comes back.
#[test]
fn styles_taken_off() -> R {
    for (n, v, decl) in [
        (65, 1, "font-weight: normal"),
        (67, 1, "font-style: normal"),
        (505, 0, "-fm-underline: none"),
    ] {
        let css = rule("normal", "self", decl);
        let (mut f, [l, ..]) = file()?;
        let o = pasted(&mut f, l, &css)?;
        let own = style_of(&f, l, o)?.local.get(&n).cloned();
        check(own == Some(Prop::Int(v)), || format!("{decl}: {own:?}"))?;
        let back = copied_css(&f, l, o)?;
        check(back == css, || format!("{decl}: copied {back:?}"))?;
    }
    Ok(())
}
