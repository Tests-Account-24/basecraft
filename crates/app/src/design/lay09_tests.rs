//! LAY-09 v1.11 vectors on the Shop file of `ui_tests`: fixed text
//! (P19–P21), symbols (P22–P23, P26) and layout calculations (P24–P25),
//! the layout saved and read back from the bytes; LAY-14 v1.1 §2.7
//! (G16–G17).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use super::*;

fn doc() -> Doc {
    let mut app = crate::ui_tests::shop_app();
    app.doc.take().unwrap()
}

/// Saves the designer's layout into `d`; a designer on it as read back.
fn save(d: &mut Doc, ds: &mut Designer) -> Designer {
    ds.apply(d);
    write_layouts(d).unwrap();
    d.db = engine::Database::load(&d.file).unwrap();
    reload_layouts(d);
    Designer::new(d, ds.index)
}

fn by_text<'a>(ds: &'a Designer, t: &str) -> &'a LayoutObject {
    ds.layout
        .objects
        .iter()
        .find(|o| o.text.as_deref() == Some(t))
        .unwrap_or_else(|| panic!("{t:?} not found"))
}

/// Key `key` of node `05/<id>/<sub…>` of layout `l` in the file.
fn node_key(d: &Doc, l: u32, id: u64, sub: &[&[u8]], key: u32) -> Option<Vec<u8>> {
    let mut out = None;
    let on = [
        vec![4],
        vec![5],
        fmstore::tables::key_number(l).unwrap(),
        vec![5],
        fmstore::tables::key_number(id as u32).unwrap(),
    ];
    d.file
        .walk_where(
            |a, _| a == 4,
            |p, c| {
                if let fmp12::Chunk::Kv { key: k, data } = c
                    && *k == key
                    && p.len() == 5 + sub.len()
                    && p[..5].iter().zip(&on).all(|(a, b)| *a == b.as_slice())
                    && p[5..].iter().zip(sub).all(|(a, b)| a == b)
                {
                    out = Some(data.to_vec());
                }
            },
        )
        .unwrap();
    out
}

/// P19–P21, P26: fixed text inserted while editing goes in at the
/// insertion point (7.1 stays 0); with a label selected or nothing, a new
/// object 23 pt high at the click moved 11 pt left and 7 pt up, 7.1 = 0,
/// the selection unchanged.
#[test]
fn p19_p21_fixed_text() {
    let mut d = doc();
    let mut ds = Designer::new(&d, 0);
    let label = ds.insert_new_text("Bonjjour".into(), 0);
    ds.sel = BTreeSet::from([label]);
    ds.place = Some(egui::pos2(517.0, 185.0));
    ds.insert_layout_text(&d, "10:11:50", "10:11:50".into(), 0, None);
    assert_eq!(ds.sel, BTreeSet::from([label]), "P20 selection kept");
    assert_eq!(ds.object(label).unwrap().text.as_deref(), Some("Bonjjour"));
    let b = by_text(&ds, "10:11:50").bounds.clone();
    assert_eq!(
        (b.left, b.top, b.bottom - b.top),
        (506.0, 178.0, 23.0),
        "P26"
    );
    ds.place = Some(egui::pos2(517.0, 485.0));
    ds.insert_layout_text(&d, "Ana", "Ana".into(), 0, None);
    assert_eq!(by_text(&ds, "Ana").bounds.top, 478.0, "P21, P26");
    // P19: `T=` being edited, the insertion point at its end.
    let t = ds.insert_new_text("T=".into(), 0);
    ds.start_text_edit(&d, t);
    ds.caret = Some((t, 2, 0));
    ds.end_text_edit();
    ds.insert_layout_text(&d, "10:11:56", "10:11:56".into(), 0, None);
    assert_eq!(ds.object(t).unwrap().text.as_deref(), Some("T=10:11:56"));
    let ds = save(&mut d, &mut ds);
    for s in ["10:11:50", "Ana", "T=10:11:56"] {
        assert_eq!(by_text(&ds, s).text_flags, Some(0), "{s}");
    }
}

/// P22–P23: *Autre symbole…*'s list starts as in FileMaker; a symbol is
/// `{{1000 + Get code}}`, alone in a new object (7.1 = 8) or at the
/// insertion point; Browse mode draws its value. `{{NomUtilisateur}}` is
/// `{{1031}}` (deduced by the spec).
#[test]
fn p22_p23_other_symbol() {
    crate::i18n::set_french(Some(true));
    let list = objects::other_symbols();
    crate::i18n::set_french(None);
    let first: Vec<&str> = list.iter().take(9).map(|x| x.0.as_str()).collect();
    assert_eq!(
        first,
        [
            "AccèsEnreg",
            "AccèsModèle",
            "AdresseIPHôte",
            "AdresseIPSystème",
            "AdresseNICSystème",
            "Appareil",
            "ApparenceSystème",
            "ArchitectureApplication",
            "AttributsConnexion",
        ]
    );
    assert_eq!((list[0].1, list[2].1), (1043, 1075));
    assert_eq!(fmstore::merge::SYM_USER, 1031);
    assert_eq!(fmp12::layouts::get_symbol("UserName"), Some(1031));
    assert_eq!(fmp12::layouts::symbol_get(1043), Some("RecordAccess"));
    let mut d = doc();
    let mut ds = Designer::new(&d, 0);
    ds.place = Some(egui::pos2(517.0, 585.0));
    ds.insert_symbol(&d, 1043);
    assert_eq!(by_text(&ds, "{{1043}}").bounds.left, 506.0, "P26");
    let s = ds.insert_new_text("S=".into(), 0);
    ds.start_text_edit(&d, s);
    ds.caret = Some((s, 2, 0));
    ds.end_text_edit();
    ds.insert_symbol(&d, 1075);
    assert_eq!(ds.object(s).unwrap().text.as_deref(), Some("S={{1075}}"));
    let ds = save(&mut d, &mut ds);
    assert_eq!(by_text(&ds, "{{1043}}").text_flags, Some(8), "P22");
    assert_eq!(by_text(&ds, "S={{1075}}").text_flags, Some(8), "P23");
    let to = (ds.layout.table_occurrence & 0xFFF) as u32;
    // P23: no host, `S=`.
    assert_eq!(print::symbols(&d.db, "S={{1075}}", to, None, None), "S=");
    assert!(!print::symbols(&d.db, "{{1043}}", to, None, None).contains("{{"));
}

/// P24–P25: a layout calculation, alone in a new object (7.1 = `A8`) or
/// at the insertion point of `C=`; the text in sub-node `01` (key `00` =
/// bytes, characters, 4) with no key `01` on the object node, the formula
/// in `90/00/05` (keys `04` the context, `05`, `06`); Browse draws the
/// result. Read back the same.
#[test]
fn p24_p25_layout_calculation() {
    let mut d = doc();
    let mut ds = Designer::new(&d, 0);
    ds.place = Some(egui::pos2(517.0, 185.0));
    assert!(!ds.insert_layout_calc(&d, "1 +"));
    assert!(ds.insert_layout_calc(&d, "\"N\" & Get ( RecordNumber )"));
    let n = by_text(&ds, "<<ƒ:\"N\" & Get ( RecordNumber )>>").id;
    assert_eq!(ds.object(n).unwrap().text_flags, Some(0xA8));
    let c = ds.insert_new_text("C=".into(), 0);
    ds.start_text_edit(&d, c);
    ds.caret = Some((c, 2, 0));
    ds.end_text_edit();
    assert!(ds.insert_layout_calc(&d, "1+2"));
    assert_eq!(ds.object(c).unwrap().text.as_deref(), Some("C=<<ƒ:1+2>>"));
    // P24's text as the French UI shows it.
    let fr = "<<ƒ:\"N\" & Obtenir ( NuméroEnreg )>>";
    ds.object_mut(n).unwrap().text = Some(fr.into());
    let calc = ds.object(n).unwrap().text_calcs.clone();
    assert_eq!(calc.len(), 1);
    let mut ds = save(&mut d, &mut ds);
    let l = ds.layout.id;
    let (n, c) = (by_text(&ds, fr).id, by_text(&ds, "C=<<ƒ:1+2>>").id);
    assert_eq!(ds.object(n).unwrap().text_flags, Some(0xA8), "P24");
    assert_eq!(ds.object(n).unwrap().text_calcs, calc);
    assert_eq!(ds.object(c).unwrap().text_flags, Some(8 | 0xA0), "P25");
    let header = |id, chars: u32| {
        let t = ds.object(id).unwrap().text.clone().unwrap();
        let bytes = fmstore::text::encode_text(&t).len() as u32;
        assert_eq!(node_key(&d, l, id, &[], 1), None, "no key 01");
        assert_eq!(
            node_key(&d, l, id, &[&[1]], 0),
            Some(
                [bytes, chars, 4]
                    .iter()
                    .flat_map(|x| x.to_be_bytes())
                    .collect()
            )
        );
        bytes
    };
    // P24: `26 23 04`; P25: `0D 0B 04`.
    assert_eq!(header(n, 0x23), 0x26, "P24");
    assert_eq!(header(c, 0x0B), 0x0D, "P25");
    let to = (ds.layout.table_occurrence & 0xFFF) as u32;
    let [hi, lo] = (to as u16 - 128).to_be_bytes();
    let calc_node: [&[u8]; 3] = [&[0x90], &[0], &[5]];
    assert_eq!(
        node_key(&d, l, n, &calc_node, 4),
        Some(vec![3, 0xD0, hi, lo])
    );
    assert_eq!(node_key(&d, l, n, &calc_node, 5), Some(calc[0].clone()));
    assert!(node_key(&d, l, n, &calc_node, 6).is_some());
    // Browse and Preview: the result in place of the placeholder.
    let o = ds.object(c).unwrap().clone();
    let shown = print::placeholders(
        &d.db,
        &o,
        (o.text.as_deref().unwrap(), &Default::default()),
        to,
        None,
        None,
    );
    assert_eq!(shown, "C=3");
    // The text edited away drops its calculation.
    ds.start_text_edit(&d, c);
    ds.text_edit.as_mut().unwrap().1 = "C=".into();
    ds.end_text_edit();
    assert!(ds.object(c).unwrap().text_calcs.is_empty());
}

/// LAY-09 v1.11 §2.1.4: each `<<ƒ:…>>` keeps its own formula when the text
/// around it, another one or the formula itself is edited, and after an
/// undo; one typed wrong stays in the text, said once.
#[test]
fn layout_calculations_follow_their_text() {
    let mut d = doc();
    let mut ds = Designer::new(&d, 0);
    let shown = |d: &Doc, ds: &Designer, id: u64| {
        let (o, to) = (ds.object(id).unwrap(), ds.layout.table_occurrence & 0xFFF);
        let text = (o.text.as_deref().unwrap(), &Default::default());
        print::placeholders(&d.db, o, text, to as u32, None, None)
    };
    let edit = |d: &Doc, ds: &mut Designer, id: u64, s: &str| {
        ds.start_text_edit(d, id);
        ds.text_edit.as_mut().unwrap().1 = s.into();
        ds.end_text_edit();
        ds.compile_typed_calcs(d);
    };
    let t = ds.insert_new_text("A=".into(), 0);
    let insert = |d: &Doc, ds: &mut Designer, at: usize, s: &str| {
        ds.start_text_edit(d, t);
        ds.caret = Some((t, at, 0));
        ds.end_text_edit();
        assert!(ds.insert_layout_calc(d, s));
    };
    insert(&d, &mut ds, 2, "1+2");
    // Before the first one, then undone.
    insert(&d, &mut ds, 0, "5*5");
    assert_eq!(shown(&d, &ds, t), "25A=3");
    ds.undo();
    assert_eq!(shown(&d, &ds, t), "A=3");
    assert_eq!(ds.object(t).unwrap().text_calcs.len(), 1);
    ds.redo();
    assert_eq!(shown(&d, &ds, t), "25A=3");
    // The first one deleted.
    edit(&d, &mut ds, t, "B=<<ƒ:1+2>>");
    assert_eq!(shown(&d, &ds, t), "B=3");
    // The formula changed in the text; one copied; one typed.
    edit(&d, &mut ds, t, "<<ƒ:1+3>> <<ƒ:1+3>>");
    edit(&d, &mut ds, t, "<<ƒ:1+3>> <<ƒ:1+3>> <<ƒ:1+3>>");
    assert_eq!(shown(&d, &ds, t), "4 4 4");
    assert!(ds.calc_error.is_none());
    // One that does not compile, before one that does.
    edit(&d, &mut ds, t, "<<ƒ:1+>> <<ƒ:1+3>>");
    assert!(ds.calc_error.take().unwrap().contains("1+"));
    ds.compile_typed_calcs(&d);
    assert!(ds.calc_error.is_none(), "said once");
    assert_eq!(shown(&d, &ds, t), " 4");
    let text = "<<ƒ:1+>> <<ƒ:1+3>>";
    let ds = save(&mut d, &mut ds);
    let id = by_text(&ds, text).id;
    assert_eq!(shown(&d, &ds, id), " 4", "read back");
}

/// LAY-14 v1.1 §2.7 (G16): Insert › Text arms the text tool with an
/// insertion point 50 pt left of and 7 pt above the click, no object;
/// typing makes the text there (7.1 = 0), selected, the pointer back.
/// G17: Insert › Line makes a 100 pt horizontal line at once (kind 4,
/// style 50).
#[test]
fn g16_g17_insert_text_and_line() {
    let mut d = doc();
    let mut ds = Designer::new(&d, 0);
    let n = ds.layout.objects.len();
    ds.place = Some(egui::pos2(517.0, 185.0));
    ds.insert_text_point();
    assert_eq!(ds.tool, Tool::Text);
    assert_eq!(ds.text_point, Some(egui::pos2(467.0, 178.0)));
    assert_eq!(ds.layout.objects.len(), n, "no object before typing");
    ds.type_at_point("Bonjjour");
    let o = by_text(&ds, "Bonjjour").clone();
    assert_eq!(
        (o.bounds.left, o.bounds.top, o.bounds.bottom),
        (467.0, 178.0, 201.0)
    );
    assert_eq!(ds.sel, BTreeSet::from([o.id]));
    assert_eq!(ds.tool, Tool::Select);
    ds.end_text_edit();
    ds.place = Some(egui::pos2(517.0, 285.0));
    ds.insert_shape(kind::LINE);
    let line = *ds.sel.first().unwrap();
    assert_eq!(ds.tool, Tool::Select);
    let ds = save(&mut d, &mut ds);
    assert_eq!(by_text(&ds, "Bonjjour").text_flags, Some(0), "G16");
    let objs = fmstore::layouts::read_objects(d.file.bytes(), ds.layout.id).unwrap();
    let r = objs.get(line as u32).unwrap().record.clone();
    let b = r.block(4).unwrap();
    let got = [1, 2, 3, 4].map(|n| b.float(n).unwrap_or(0.0));
    assert_eq!(got, [285.0, 467.0, 285.0, 567.0], "G17");
    assert_eq!(r.int(1), Some(4));
    let nine = r.block(9).unwrap();
    assert_eq!((nine.int(1), nine.int(2)), (Some(4), Some(0)));
    let o = ds.object(line).unwrap();
    assert_eq!(ObjectStyle::parse(&o.style_raw).object_type, 50);
}

/// LAY-09 §2.5: names typed or pasted are stored as identifiers, with the bit.
#[test]
fn typed_merge_field_is_live() {
    let mut d = doc();
    let mut ds = Designer::new(&d, 0);
    let field = d.db.tables[0].fields[0].name.clone();
    let id = ds.insert_new_text("Text".into(), 0);
    ds.text_edit = Some((id, format!("A=<<{field}>>")));
    ds.end_text_edit();
    ds.paste_plain_text(&format!("B=<<{field}>> {{{{PageNumber}}}}"));
    let ds = save(&mut d, &mut ds);
    for p in ["A=", "B="] {
        let o = ds
            .layout
            .objects
            .iter()
            .find(|o| o.text.as_deref().is_some_and(|t| t.starts_with(p)));
        assert_eq!(o.unwrap().text_flags, Some(8), "{p}");
    }
}

/// LAY-09 §2.1: Insert › Merge Variable while a text is typed goes in at
/// its insertion point, which is then between its signs.
#[test]
fn merge_variable_while_typing() {
    let mut d = doc();
    let mut ds = Designer::new(&d, 0);
    let id = ds.insert_new_text("Total: ".into(), 0);
    ds.settle();
    ds.text_edit = Some((id, "Total: !".into()));
    ds.caret = Some((id, 7, 0));
    ds.insert_merge_variable(&d);
    assert_eq!(ds.text_edit, Some((id, "Total: <<$$>>!".into())));
    assert_eq!(ds.put_caret, Some(11));
    ds.end_text_edit();
    let n = ds.layout.objects.len();
    // Nothing typed in: a text of its own.
    ds.caret = None;
    ds.insert_merge_variable(&d);
    assert_eq!(ds.layout.objects.len(), n + 1);
    let ds = save(&mut d, &mut ds);
    assert_eq!(by_text(&ds, "Total: <<$$>>!").text_flags, Some(8));
}
