//! What an edit or a copy keeps, read back from the bytes: a text's style
//! runs, a button bar's active segment, a duplicated layout's triggers, and
//! objects copied from one file into another whose numbers differ.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use super::*;
use fmp12::schema::DataType;
use fmp12::schema_edit::FieldSpec;
use fmp12::scripts::{Script, Step, StepParams, id as sid};
use fmp12::triggers::{Trigger, event};
use fmstore::styled::{CharStyle, ParaStyle, attr};

const PLAIN: CharStyle = CharStyle([0, 0, 0, 0, 0, 0, 0, 12, 0, 0, 0, 255, 0]);

fn saved(d: &mut Doc, ds: &mut Designer) -> Designer {
    ds.apply(d);
    write_layouts(d).unwrap();
    d.db = engine::Database::load(&d.file).unwrap();
    reload_layouts(d);
    Designer::new(d, ds.index)
}

/// The characters of `o` in bold.
fn bold(o: &LayoutObject) -> String {
    let st = styled_text(o).unwrap_or_default();
    let on = |i: usize| {
        let run = st.chars.iter().rev().find(|r| r.0 as usize <= i);
        run.is_some_and(|r| r.1.face() & fmstore::styled::face::BOLD != 0)
    };
    let c = o.text.as_deref().unwrap_or("").chars().enumerate();
    c.filter(|(i, _)| on(*i)).map(|(_, c)| c).collect()
}

/// One character typed in a text with a bold word and a centred second
/// line: both stay, saved and read back; the merge field too.
#[test]
fn an_edited_text_keeps_its_styles() {
    let mut d = crate::ui_tests::shop_app().doc.take().unwrap();
    let index = d.layouts.iter().position(|l| l.name == "Invoices").unwrap();
    let mut ds = Designer::new(&d, index);
    let id = ds.insert_new_text("Total dû\r<<ClientName>>".into(), 0);
    let mut ds = saved(&mut d, &mut ds);
    let o = ds.layout.objects.iter_mut().find(|o| o.id == id).unwrap();
    let mut st = styled_text(o).unwrap_or_default();
    st.text = o.text.clone().unwrap();
    st.apply_chars(6..8, PLAIN, |c| c.set_attr(attr::BOLD, true));
    st.apply_paras(9..9, ParaStyle::new(0, 1.0, 1), |p| p.set_align(2));
    let paras = st.paras.clone();
    set_styled_text(o, st);
    let mut ds = saved(&mut d, &mut ds);
    assert_eq!(bold(ds.object(id).unwrap()), "dû");
    ds.start_text_edit(&d, id);
    let (_, t) = ds.text_edit.as_mut().unwrap();
    assert!(t.contains("<<ClientName>>"), "{t}");
    *t = t.replace("Total", "Totaux");
    ds.end_text_edit();
    let ds = saved(&mut d, &mut ds);
    let o = ds.object(id).unwrap();
    let text = o.text.as_deref().unwrap();
    assert!(text.starts_with("Totaux dû\r<<"), "{text}");
    assert_eq!(bold(o), "dû");
    let now = styled_text(o).unwrap().paras;
    assert_eq!(now.len(), paras.len());
    assert_eq!(now.last().unwrap().1, paras.last().unwrap().1);
    assert_eq!(now.last().unwrap().0, paras.last().unwrap().0 + 1);
}

/// A duplicated button bar's active segment is one of its own.
#[test]
fn a_duplicated_button_bar_selects_its_own_segment() {
    let d = crate::ui_tests::shop_app().doc.take().unwrap();
    let mut ds = Designer::new(&d, 0);
    let rect = Bounds {
        top: 300.0,
        left: 50.0,
        bottom: 330.0,
        right: 350.0,
    };
    ds.insert_button_bar(rect);
    let bar = |ds: &Designer, n: usize| {
        let mut b = ds
            .layout
            .objects
            .iter()
            .filter(|o| o.kind == fmp12::layouts::kind::BUTTON_BAR);
        b.nth(n).unwrap().clone()
    };
    let first = bar(&ds, 0).id;
    let segments = |ds: &Designer, bar: u64| -> Vec<u64> {
        let o = ds.layout.objects.iter().filter(|o| o.parent == Some(bar));
        o.map(|o| o.id).collect()
    };
    let active = segments(&ds, first)[1];
    let o = ds
        .layout
        .objects
        .iter_mut()
        .find(|o| o.id == first)
        .unwrap();
    o.selected = Some(active);
    ds.sel = BTreeSet::from([first]);
    ds.duplicate();
    let bars = [bar(&ds, 0), bar(&ds, 1)];
    let copy = bars.iter().find(|b| b.id != first).unwrap();
    assert_eq!(copy.selected, Some(segments(&ds, copy.id)[1]));
    assert_eq!(ds.object(first).unwrap().selected, Some(active));
}

/// Layouts › Duplicate Layout: the copy's triggers fire at once, not only
/// once the file is opened again.
#[test]
fn a_duplicated_layout_has_its_triggers() {
    let mut d = crate::ui_tests::shop_app().doc.take().unwrap();
    let index = d.layouts.iter().position(|l| l.name == "Invoices").unwrap();
    let t = |event| Trigger {
        event,
        script: 7,
        modes: fmp12::triggers::mode::BROWSE,
        parameter: None,
    };
    let mut ds = Designer::new(&d, index);
    ds.layout.triggers = vec![t(event::LAYOUT_ENTER)];
    let o = ds.layout.objects.iter_mut().find(|o| o.id == 100).unwrap();
    o.triggers = vec![t(event::OBJECT_ENTER)];
    saved(&mut d, &mut ds);
    let at = run_layout_op(&mut d, index, &LayoutOp::Duplicate).unwrap();
    let l = &d.layouts[at];
    assert_ne!(at, index);
    assert_eq!(d.triggers.layouts[&l.id], [t(event::LAYOUT_ENTER)]);
    let field = l.objects.iter().find(|o| o.kind == kind::FIELD).unwrap();
    assert_eq!(
        d.triggers.objects[&(l.id, field.id)],
        [t(event::OBJECT_ENTER)]
    );
}

/// Another file with the shop's names under other numbers, no `Size`
/// field, no script « Only there ».
fn other_file() -> Doc {
    let new = fmp12::schema_edit::new_file("Misc").unwrap();
    let mut file = fmp12::File::from_bytes(new).unwrap();
    let mut db = engine::Database::load(&file).unwrap();
    db.add_table(&mut file, "Filler").unwrap();
    let i = db.add_table(&mut file, "Invoices").unwrap();
    let c = db.add_table(&mut file, "Clients").unwrap();
    for (t, names) in [
        (i, ["Pad", "ClientName", "ClientId"]),
        (c, ["Pad", "Name", "Id"]),
    ] {
        for n in names {
            let f = FieldSpec::new(n, DataType::Text);
            db.add_field(&mut file, t, &f).unwrap();
        }
    }
    for n in ["Colours", "Sizes"] {
        let v = fmp12::valuelists::Source::Custom("a\rb".into());
        db.add_value_list(&mut file, n, &v).unwrap();
    }
    let bytes = db.save(&file).unwrap();
    let file = fmp12::File::from_bytes(bytes).unwrap();
    let bytes = with_scripts(&file, &["Beep", "Other", "Go"]);
    let mut app = crate::App::default();
    app.open("Other".into(), bytes);
    app.doc.take().unwrap()
}

/// `file` with empty scripts of these names, numbered from 1.
fn with_scripts(file: &fmp12::File, names: &[&str]) -> Vec<u8> {
    let s = names.iter().zip(1..).map(|(n, id)| Script {
        id,
        name: (*n).into(),
        ..Default::default()
    });
    fmp12::scripts_save::save_scripts(file, &s.collect::<Vec<_>>()).unwrap()
}

fn perform(script: u32) -> Step {
    let mut s = Step::new(sid::PERFORM_SCRIPT);
    s.params = StepParams::PerformScript {
        script: Some(script),
        parameter: None,
    };
    s
}

/// Objects copied in one file and pasted in another go to the fields,
/// scripts, value lists… of the same name there, saved and read back; what
/// that file has not is left out and told.
#[test]
fn objects_pasted_into_another_file_follow_the_names() {
    let _one = crate::fmclip::tests::ONE.lock();
    let mut src = crate::ui_tests::shop_app().doc.take().unwrap();
    let bytes = with_scripts(&src.file, &["Go", "Only there"]);
    src.file = src.file.replaced(bytes).unwrap();
    let ids = |d: &Doc, table: &str, field: &str| -> (u32, u32) {
        let o = d.db.occurrences.iter().find(|o| o.name == table).unwrap();
        let f = d.db.table_of(o.id).unwrap().field_by_name(field);
        (o.id, f.unwrap().id)
    };
    let tokens = |d: &Doc, s: &str| {
        let n = fmp12::calc::FileNames::load(&d.file).unwrap();
        fmp12::calc::compile(s, ids(d, "Invoices", "ClientId").0, &n)
            .unwrap()
            .tokens
    };
    let text = |d: &Doc, t: &[u8]| {
        let n = fmp12::calc::FileNames::load(&d.file).unwrap();
        script::xmlcopy::calc_text(t, &n)
    };
    let formula = "Clients::Name & Invoices::ClientId";
    let on = |d: &Doc| d.layouts.iter().position(|l| l.name == "Invoices").unwrap();
    let mut ds = Designer::new(&src, on(&src));
    let sizes = src
        .db
        .value_lists
        .iter()
        .find(|v| v.name == "Sizes")
        .unwrap()
        .id;
    let tip = tokens(&src, formula);
    let lost = tokens(&src, "Invoices::Size");
    for o in ds.layout.objects.iter_mut() {
        // 100 ClientId, 101 ClientName, 102 Size.
        match o.id {
            100 => {
                o.value_list = Some(sizes);
                o.tooltip = Some(tip.clone());
                o.hide = Some(lost.clone());
                o.triggers = [(event::OBJECT_ENTER, 1), (event::OBJECT_EXIT, 2)]
                    .map(|(event, script)| Trigger {
                        event,
                        script,
                        modes: fmp12::triggers::mode::BROWSE,
                        parameter: None,
                    })
                    .to_vec();
            }
            101 => o.button = Some(perform(1)),
            _ => {}
        }
    }
    let label = ds.insert_new_text("Client <<Clients::Name>>, <<ClientId>>".into(), 0);
    // A portal on Clients sorted by Name, a field in its row; a picture.
    let (clients, name) = ids(&src, "Clients", "Name");
    let at = |top: f64| Bounds {
        top,
        left: 300.0,
        bottom: top + 40.0,
        right: 500.0,
    };
    let portal = ds.add(LayoutObject {
        kind: kind::PORTAL,
        portal: Some((0x104000 | u64::from(clients), 1, 2)),
        portal_sort: vec![fmp12::graph::SortKey::new(
            clients,
            name,
            fmp12::scripts::SortOrder::CustomReversed(sizes),
        )],
        bounds: at(300.0),
        ..Default::default()
    });
    let row = ds.add(LayoutObject {
        kind: kind::FIELD,
        parent: Some(portal),
        field: Some((0x104000 | u64::from(clients), name.into(), 1)),
        bounds: Bounds {
            top: 2.0,
            left: 2.0,
            bottom: 20.0,
            right: 90.0,
        },
        ..Default::default()
    });
    let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
    png.extend([0, 0, 0, 3, 0, 0, 0, 2, 8, 6, 0, 0, 0, 0, 0, 0, 0]);
    let picture = ds.insert_picture(&src, "p.png", png.clone()).unwrap();
    // A font only the first file's catalogue has, over « Client ».
    let font = ds.ensure_font(&mut src, "Papyrus", None).unwrap();
    let mut ds = saved(&mut src, &mut ds);
    let o = ds
        .layout
        .objects
        .iter_mut()
        .find(|o| o.id == label)
        .unwrap();
    let mut st = styled_text(o).unwrap_or_default();
    st.text = o.text.clone().unwrap();
    st.apply_chars(0..6, PLAIN, |c| {
        c.set_mask(c.mask() | fmstore::styled::mask::FONT);
        c.set_font(font);
    });
    set_styled_text(o, st);
    ds.sel = BTreeSet::from([100, 101, 102, label, portal, row, picture]);
    crate::fmclip::copy_layout(&ds, &src, None).unwrap();
    ds.copy();

    let mut d = other_file();
    assert_ne!(
        ids(&d, "Invoices", "ClientId"),
        ids(&src, "Invoices", "ClientId")
    );
    let mut to = Designer::new(&d, on(&d));
    let before = to.layout.objects.len();
    let mut error = None;
    assert!(crate::fmclip::paste_foreign(
        &mut to, &mut d, None, &mut error
    ));
    let told = error.unwrap();
    for n in ["Invoices::Size", "Only there"] {
        assert!(told.contains(n), "{told}");
    }
    assert_eq!(to.layout.objects.len(), before + 6, "all but Size");
    let to = saved(&mut d, &mut to);
    let new: Vec<&LayoutObject> = to.layout.objects[before..].iter().collect();
    let on_field = |f: &str| -> &LayoutObject {
        let (t, f) = ids(&d, "Invoices", f);
        let is = |o: &&&LayoutObject| {
            (o.field).is_some_and(|x| (x.0 & 0xFFF, x.1) == (t.into(), f.into()))
        };
        new.iter().find(is).unwrap()
    };
    let (t, f) = ids(&d, "Clients", "Name");
    let p = new.iter().find(|o| o.portal.is_some()).unwrap();
    assert_eq!(p.portal.unwrap().0 & 0xFFF, u64::from(t));
    assert_eq!((p.portal_sort[0].to, p.portal_sort[0].field), (t, f));
    // Sorted by the value list of the same name.
    let list = d.db.value_lists.iter().find(|v| v.name == "Sizes").unwrap();
    assert_eq!(
        p.portal_sort[0].order,
        fmp12::scripts::SortOrder::CustomReversed(list.id)
    );
    let row = new.iter().find(|o| o.parent == Some(p.id)).unwrap();
    let field = row.field.unwrap();
    assert_eq!((field.0 & 0xFFF, field.1), (t.into(), f.into()));
    let shown = new.iter().find_map(|o| o.picture).unwrap();
    assert_eq!(d.db.pictures[&shown].data(), png);
    let o = on_field("ClientId");
    let list = d.db.value_lists.iter().find(|v| Some(v.id) == o.value_list);
    assert_eq!(list.unwrap().name, "Sizes");
    assert_eq!(text(&d, o.tooltip.as_ref().unwrap()), formula);
    let kept = text(&d, o.hide.as_ref().unwrap());
    assert!(kept.starts_with("/*") && kept.contains("Size"), "{kept}");
    let scripts: Vec<u32> = o.triggers.iter().map(|t| t.script).collect();
    assert_eq!(scripts, [3], "Go is script 3 here");
    let b = on_field("ClientName").button.as_ref().unwrap();
    assert_eq!(b.params, perform(3).params);
    let t = new.iter().find(|o| o.kind == kind::TEXT).unwrap();
    let shown =
        d.db.merge_names(t.text.as_ref().unwrap(), ids(&d, "Invoices", "Pad").0);
    assert_eq!(shown, "Client <<Clients::Name>>, <<ClientId>>");
    let fonts = fmstore::themes::read_fonts(d.file.bytes()).unwrap();
    let names: Vec<&str> = run_fonts(t)
        .iter()
        .map(|f| fonts[f].name.as_str())
        .collect();
    assert_eq!(names, ["Papyrus"]);

    // In the file they come from, nothing is translated.
    let mut error = None;
    assert!(!crate::fmclip::paste_foreign(
        &mut ds, &mut src, None, &mut error
    ));
}

/// A formula naming a field the other file has not is kept as a comment
/// there, whatever it is made of; never with the first file's numbers.
#[test]
fn a_formula_with_comments_pasted_into_another_file() {
    let _one = crate::fmclip::tests::ONE.lock();
    let src = crate::ui_tests::shop_app().doc.take().unwrap();
    let on = |d: &Doc| d.layouts.iter().position(|l| l.name == "Invoices").unwrap();
    let names = |d: &Doc| fmp12::calc::FileNames::load(&d.file).unwrap();
    let long = format!("Invoices::Size & \"{}\"", "*/".repeat(16_000));
    for (formula, want) in [
        (
            "/* note */ Invoices::Size",
            "/*/ * note * / Invoices::Size*/",
        ),
        (
            "Invoices::Size /* note */",
            "/*Invoices::Size / * note * / */",
        ),
        ("Invoices::Size & \"/*\"", "/*Invoices::Size & \"/ *\"*/"),
        ("Invoices::Size // a/", "/*Invoices::Size // a/ */"),
        (&long, "/*?*/"),
    ] {
        let mut ds = Designer::new(&src, on(&src));
        let tokens = fmp12::calc::compile(formula, 0, &names(&src)).unwrap();
        let o = ds.layout.objects.iter_mut().find(|o| o.id == 100).unwrap();
        o.tooltip = Some(tokens.tokens);
        ds.sel = BTreeSet::from([100]);
        crate::fmclip::copy_layout(&ds, &src, None).unwrap();
        ds.copy();
        let mut d = other_file();
        let mut to = Designer::new(&d, on(&d));
        let mut error = None;
        assert!(crate::fmclip::paste_foreign(
            &mut to, &mut d, None, &mut error
        ));
        assert!(error.unwrap().contains("Invoices::Size"));
        let tip = to.layout.objects.last().unwrap().tooltip.as_ref().unwrap();
        assert_eq!(script::xmlcopy::calc_text(tip, &names(&d)), want);
        // A chart's formula is compiled again from it.
        assert!(fmp12::calc::compiled(tip).is_ok());
    }
}

/// Finding 245: a formula with a plug-in's function, renumbered for the
/// other file, has no executable form there: kept as a comment, it does
/// not keep the file from being saved.
#[test]
fn a_pasted_plugin_formula_does_not_block_the_save() {
    let _one = crate::fmclip::tests::ONE.lock();
    let src = crate::ui_tests::shop_app().doc.take().unwrap();
    let on = |d: &Doc| d.layouts.iter().position(|l| l.name == "Invoices").unwrap();
    let names = |d: &Doc| fmp12::calc::FileNames::load(&d.file).unwrap();
    // CAL-42b §2.1, shape E, after `&`.
    let x = fmp12::calc::compile("Invoices::ClientId&\"x\"", 0, &names(&src)).unwrap();
    let mut formula = x.tokens;
    let end = fmp12::save::text_literal_tokens("x");
    formula.truncate(formula.strip_suffix(&end[..]).unwrap().len());
    formula.extend(b"\x1D\0\0\x15PLUG\0\x01");
    assert!(fmp12::calc::compiled(&formula).is_err());
    let mut ds = Designer::new(&src, on(&src));
    let o = ds.layout.objects.iter_mut().find(|o| o.id == 100).unwrap();
    o.tooltip = Some(formula);
    ds.sel = BTreeSet::from([100]);
    // No file, so no XML, has that formula; the object list does.
    crate::fmclip::copy_layout(&ds, &src, None).unwrap_err();
    ds.copy();
    let mut d = other_file();
    let mut to = Designer::new(&d, on(&d));
    let mut error = None;
    assert!(crate::fmclip::paste_foreign(
        &mut to, &mut d, None, &mut error
    ));
    let to = saved(&mut d, &mut to);
    let tip = to.layout.objects.last().unwrap().tooltip.as_ref().unwrap();
    let tip = script::xmlcopy::calc_text(tip, &names(&d));
    assert_eq!(tip, "/*?*/");
    assert!(error.is_some(), "the user is told");
}
