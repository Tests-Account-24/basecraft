//! Decodes the themes of the FileMaker starter templates and checks values
//! verified by hand against FileMaker's theme CSS. Skips when the templates
//! are absent (e.g. on CI). Override the location with FMP12_TEMPLATES.

use std::path::PathBuf;

use fmp12::theme::{self, ICON, INNER_BORDER, NORMAL, ObjectStyle, PropsExt, SELF, Unit, prop};

fn template_dir() -> Option<PathBuf> {
    let dir = std::env::var_os("FMP12_TEMPLATES")
        .map(PathBuf::from)
        .unwrap_or_else(|| r"C:\Program Files\FileMaker\FileMaker Pro\DynamicTemplates".into());
    dir.is_dir().then_some(dir)
}

#[test]
fn every_template_theme_decodes() {
    let Some(dir) = template_dir() else {
        eprintln!("no FileMaker templates found, skipping");
        return;
    };
    let mut n = 0;
    for t in std::fs::read_dir(dir).unwrap() {
        let Ok(files) = std::fs::read_dir(t.unwrap().path()) else {
            continue;
        };
        for f in files {
            let f = f.unwrap().path();
            if f.extension().is_none_or(|e| e != "fmp12") {
                continue;
            }
            let file = fmp12::File::open(&f).unwrap();
            let themes = theme::themes(&file).unwrap();
            assert!(!themes.is_empty(), "{}", f.display());
            for th in &themes {
                assert!(th.id.starts_with("com.filemaker.theme."), "{}", th.id);
                assert!(th.styles.len() >= 30, "{}: {}", f.display(), th.name);
                // Every named style has its displayed name (key 23), but one
                // that Apex Blue leaves without.
                let unnamed = |k: &str| k.is_empty() || k == "navigation_button";
                for (_, key) in th.styles.keys().filter(|k| !unnamed(&k.1)) {
                    assert!(th.names.contains_key(key), "{}: {key}", th.name);
                }
            }
            for l in fmp12::layouts::layouts(&file).unwrap() {
                if l.theme == 0 {
                    continue;
                }
                let th = themes.iter().find(|t| t.number == l.theme).unwrap();
                assert_eq!(ObjectStyle::of_layout(&l).object_type, 20);
                for o in &l.objects {
                    let s = ObjectStyle::parse(&o.style_raw);
                    assert!(
                        !th.resolve(&s, SELF, NORMAL).is_empty(),
                        "{}: {} object {} type {}",
                        f.display(),
                        l.name,
                        o.id,
                        s.object_type
                    );
                }
            }
            n += 1;
        }
    }
    assert!(n > 0);
}

#[test]
fn universal_touch_matches_css() {
    let Some(dir) = template_dir() else { return };
    let file = fmp12::File::open(dir.join("Contacts").join("en.fmp12")).unwrap();
    let themes = theme::themes(&file).unwrap();
    let ut = &themes[0];
    assert_eq!((ut.number, ut.name.as_str()), (1, "Universal Touch"));
    assert_eq!(ut.id, "com.filemaker.theme.universal_touch");
    let fonts = theme::fonts(&file).unwrap();

    // button:normal .self — #007aff, 16pt, centred both ways, no border.
    let button = ObjectStyle {
        object_type: 80,
        ..Default::default()
    };
    let p = ut.resolve(&button, SELF, NORMAL);
    assert_eq!(p.color(prop::COLOR).unwrap().hex(), "#007aff");
    let size = p.length(prop::FONT_SIZE).unwrap();
    assert_eq!((size.value, size.unit), (16.0, Unit::Pt));
    assert_eq!(p.enum_value(prop::TEXT_ALIGN), Some(2));
    assert_eq!(p.enum_value(prop::VERTICAL_ALIGN), Some(1));
    assert_eq!(p.enum_value(prop::BORDER_STYLE), Some(1));
    assert_eq!(p.color(prop::BACKGROUND_COLOR).unwrap().a, 0.0);
    assert_eq!(p.length(prop::LINE_HEIGHT).unwrap().unit, Unit::Line);
    let family = p.enum_value(prop::FONT_FAMILY).unwrap() as u32 + 128;
    assert_eq!(fonts[&family], "arial,sans-serif");
    // button:normal .inner_border — padding 0.88em 0.75em 0.63em 0.75em.
    let pad = ut.resolve(&button, INNER_BORDER, NORMAL);
    let em: Vec<f64> = (0..4)
        .map(|i| pad.length(prop::PADDING + i).unwrap().value)
        .collect();
    assert_eq!(em, [0.88, 0.75, 0.63, 0.75]);
    // button:pressed .icon — -fm-icon-color rgba(50%, 74.17%, 100%).
    let icon = ut.resolve(&button, ICON, 3);
    assert_eq!(icon.color(514).unwrap().hex(), "#80bdff");

    // edit_box: bottom border only, #c8c7cc 1pt; :focus #0070cf.
    let edit = ObjectStyle {
        object_type: 61,
        ..Default::default()
    };
    let p = ut.resolve(&edit, SELF, NORMAL);
    let styles: Vec<_> = (0..4)
        .map(|i| p.enum_value(prop::BORDER_STYLE + i).unwrap())
        .collect();
    assert_eq!(styles, [1, 1, 5, 1]);
    assert_eq!(p.color(prop::BORDER_COLOR + 2).unwrap().hex(), "#c8c7cc");
    assert_eq!(p.length(prop::BORDER_WIDTH + 2).unwrap().value, 1.0);
    let focus = ut.resolve(&edit, SELF, 4);
    assert_eq!(focus.color(prop::BORDER_COLOR).unwrap().hex(), "#0070cf");

    // button_bar: 4pt corner radius.
    let bar = ObjectStyle {
        object_type: 78,
        ..Default::default()
    };
    let p = ut.resolve(&bar, SELF, NORMAL);
    let theme::Value::Pair(h, _) = &p[&prop::BORDER_RADIUS] else {
        panic!("radius")
    };
    assert_eq!((h.value, h.unit), (4.0, Unit::Pt));

    // A text object styled "small-primary-text" (13pt) on "Contact List".
    let layouts = fmp12::layouts::layouts(&file).unwrap();
    let list = layouts.iter().find(|l| l.name == "Contact List").unwrap();
    assert_eq!(list.theme, 1);
    let o = list
        .objects
        .iter()
        .find(|o| o.style == "small-primary-text")
        .unwrap();
    let s = ObjectStyle::parse(&o.style_raw);
    assert_eq!(s.object_type, 70);
    let p = ut.resolve(&s, SELF, NORMAL);
    assert_eq!(p.length(prop::FONT_SIZE).unwrap().value, 13.0);
    assert_eq!(p.color(prop::COLOR).unwrap().hex(), "#000000");
    // The layout background is white.
    let bg = ut.resolve(&ObjectStyle::of_layout(list), SELF, NORMAL);
    assert!(bg.color(prop::BACKGROUND_COLOR).is_some());
}

/// BaseCraft's own theme (new files): FileMaker Pro 26 draws no text in a
/// text object whose `.text` element has no height; the `.text` rule
/// `height: 100%` makes text, edit boxes and buttons show (checked in
/// FileMaker, Browse and Layout modes).
#[test]
fn plain_theme_gives_text_a_box() {
    let file = fmp12::File::from_bytes(fmp12::schema_edit::new_file("T").unwrap()).unwrap();
    let themes = theme::themes(&file).unwrap();
    assert_eq!(themes[0].id, "org.basecraft.theme.plain");
    let fonts = theme::fonts(&file).unwrap();
    for ty in [61, 70, 80] {
        let s = ObjectStyle {
            object_type: ty,
            ..Default::default()
        };
        let text = themes[0].resolve(&s, theme::TEXT, NORMAL);
        let h = text.length(110).unwrap();
        assert_eq!((h.value, h.unit), (100.0, Unit::Percent), "type {ty}");
        let p = themes[0].resolve(&s, SELF, NORMAL);
        let family = p.enum_value(prop::FONT_FAMILY).unwrap() as u32 + 128;
        assert!(fonts.contains_key(&family), "type {ty}");
        assert_eq!(p.color(prop::COLOR).unwrap().hex(), "#000000");
    }
}

/// BaseCraft's own theme: FileMaker Pro 26 draws nothing for a field
/// control whose type has no default style in the theme. With only a
/// `.self` rule it draws the box of a pop-up menu, drop-down list or
/// calendar but no text, and nothing of a checkbox or radio button set;
/// with `.text` positioned too, the text and the sets' first item; with
/// `.icon` and `:checked .icon { -fm-icon }`, everything (checked in
/// FileMaker, Browse and Layout modes). The styles now exceed 1000 bytes
/// and are a long value `[6].[5].[1].[22]`.
#[test]
fn plain_theme_draws_field_controls() {
    let file = fmp12::File::from_bytes(fmp12::schema_edit::new_file("T").unwrap()).unwrap();
    let th = &theme::themes(&file).unwrap()[0];
    let absolute = |p: &theme::Props| {
        p.enum_value(121) == Some(3)
            && p.enum_value(123) == Some(1)
            && [117, 119].iter().all(|i| p.length(*i).is_some())
    };
    // (type, `.icon` icon, `:checked .icon` icon)
    for (ty, icon, checked) in [
        (62, Some(2), None),
        (63, Some(2), None),
        (66, Some(3), None),
        (64, None, Some(6)),
        (65, None, Some(5)),
    ] {
        let rules = &th.styles[&(ty, String::new())];
        assert!(rules.contains_key(&(SELF, NORMAL)), "type {ty}");
        assert!(absolute(&rules[&(theme::TEXT, NORMAL)]), "type {ty}");
        let i = &rules[&(ICON, NORMAL)];
        assert!(absolute(i), "type {ty}");
        assert_eq!(i.enum_value(513), icon, "type {ty}");
        let c = rules.get(&(ICON, 7)).and_then(|p| p.enum_value(513));
        assert_eq!(c, checked, "type {ty}");
    }
    let i = &th.styles[&(65, String::new())][&(ICON, NORMAL)];
    let w = i.length(109).unwrap();
    assert_eq!((w.value, w.unit), (1.0, Unit::Em));
    // The long value: key 0 = length, keys 1… = 1000-byte chunks.
    let mut chunks = Vec::new();
    file.walk(|p, c| {
        if fmp12::int_path(p).as_deref() == Some(&[6, 5, 1, 22])
            && let fmp12::Chunk::Kv { key, data } = c
        {
            chunks.push((*key, data.len()));
        }
    })
    .unwrap();
    assert_eq!(chunks[0], (0, 4));
    assert!(chunks[1..].iter().all(|c| c.1 <= 1000));
}
