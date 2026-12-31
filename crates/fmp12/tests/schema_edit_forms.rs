//! What the schema editor stores: one form per text, identifiers and
//! indexes as FileMaker keys them, and an options dialog confirmed with no
//! change that loses nothing. Synthetic files only.

// Helpers outside #[test] functions may unwrap, expect and panic too.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use fmp12::File;
use fmp12::graph::Predicate;
use fmp12::schema::{DataType, Field, Indexing, Records, SummaryOp};
use fmp12::schema_edit::{
    CustomFunctionSpec, EditError, Editor, FieldSpec, FieldType, Lookup, NoMatch, RelationshipSpec,
};
use fmp12::valuelists::Source;
use fmstore::tree::{ItemKey, ItemKind};

type Items = BTreeMap<ItemKey, Vec<u8>>;

fn new() -> Editor {
    let f = File::from_bytes(fmp12::schema_edit::new_file("T").unwrap()).unwrap();
    Editor::open(&f).unwrap()
}

fn file(ed: Editor) -> File {
    File::from_bytes(ed.finish().unwrap()).unwrap()
}

/// Saved and opened again.
fn again(ed: Editor) -> Editor {
    Editor::open(&file(ed)).unwrap()
}

fn items(f: &File) -> Items {
    fmstore::tree::scan_items(f.bytes())
        .unwrap()
        .into_iter()
        .collect()
}

fn key(n: u32) -> Vec<u8> {
    fmstore::tables::key_number(n).unwrap()
}

/// Full key of `path`, each a key number, then the raw keys `rest`.
fn at(path: &[u32], rest: &[&[u8]]) -> Vec<Vec<u8>> {
    let raw = rest.iter().map(|k| k.to_vec());
    path.iter().map(|n| key(*n)).chain(raw).collect()
}

fn value(f: &File, full: Vec<Vec<u8>>) -> Option<Vec<u8>> {
    items(f).remove(&ItemKey::value(full))
}

/// `f` with the values `v` put at raw keys.
fn put(f: &File, v: &[(Vec<Vec<u8>>, Vec<u8>)]) -> File {
    let mut b = f.bytes().to_vec();
    let changes = v
        .iter()
        .map(|(k, v)| (ItemKey::value(k.clone()), Some(v.clone())))
        .collect();
    fmstore::update::commit(&mut b, &changes, Default::default()).unwrap();
    File::from_bytes(b).unwrap()
}

/// STO-04 §2.4: no key holds both a direct value and a node.
fn one_form(f: &File) {
    let all = items(f);
    for k in all.keys().filter(|k| k.kind == ItemKind::Value) {
        let node = ItemKey::marker(k.full.clone());
        let next = all.range(node..).find(|(n, _)| *n != k);
        assert!(
            !next.is_some_and(|(n, _)| n.full.starts_with(&k.full)),
            "{:02X?} is a value and a node",
            k.full
        );
    }
}

fn field(f: &File, t: u32, id: u32) -> Field {
    let tables = fmp12::schema::tables(f).unwrap();
    tables.iter().find(|x| x.id == t).unwrap().fields[&id].clone()
}

/// W4, the storage and indexing word.
fn w4(f: &File, t: u32, id: u32) -> u16 {
    let o = field(f, t, id).options;
    u16::from_be_bytes([o[8], o[9]])
}

fn entry(t: u32, f: u32, k: u8) -> Vec<Vec<u8>> {
    at(&[t, 3, 5, f], &[&[k]])
}

const TEXTS: [&str; 4] = ["日本語", "note", "Prix en €", ""];

/// A comment, a lookup constant and a validation message, over 1000
/// characters or not Latin, written, changed, cleared.
#[test]
fn field_texts_have_one_form() {
    let mut ed = new();
    let t = ed.table_id("T").unwrap();
    let to = ed.occurrence_id("T").unwrap();
    let k = ed
        .add_field(t, &FieldSpec::new("k", DataType::Number))
        .unwrap();
    let other = ed.add_occurrence(t, "autre").unwrap();
    ed.add_relationship(&RelationshipSpec::equal(to, k, other, k))
        .unwrap();
    let long = "x".repeat(2000);
    let mut spec = FieldSpec::new("名", DataType::Text);
    spec.comment = long.clone();
    let f = ed.add_field(t, &spec).unwrap();
    for text in TEXTS.into_iter().chain([long.as_str(), "€", ""]) {
        // With other options, then alone.
        spec.comment = text.into();
        spec.validation.not_empty = !spec.validation.not_empty;
        spec.validation.message = (!text.is_empty()).then(|| format!("\"{text}\""));
        spec.auto_enter.lookup = (!text.is_empty()).then(|| Lookup {
            context: to,
            from: other,
            field: k,
            no_match: NoMatch::Constant(text.into()),
            copy_empty: false,
        });
        ed.set_field(t, f, &spec).unwrap();
        let g = file(ed);
        one_form(&g);
        let read = field(&g, t, f);
        assert_eq!((read.name.as_str(), read.comment.as_str()), ("名", text));
        assert_eq!(read.lookup_constant, text);
        ed = Editor::open(&g).unwrap();
        assert_eq!(ed.field_spec(t, f).unwrap(), spec);
        spec.comment = format!("{text}!");
        ed.set_field(t, f, &spec).unwrap();
        let g = file(ed);
        one_form(&g);
        assert_eq!(field(&g, t, f).comment, spec.comment);
        ed = Editor::open(&g).unwrap();
    }
}

/// Names of tables, occurrences, layouts, value lists and custom
/// functions, and parameters: written as nodes, renamed, all found again.
#[test]
fn names_have_one_form_and_an_index() {
    let mut ed = new();
    let (t, to, l) = ed.add_table("顧客").unwrap();
    let occ = ed.add_occurrence(t, "Йод").unwrap();
    let copy = ed.duplicate_layout(l.unwrap(), "複写").unwrap();
    let vl = ed
        .add_value_list("値", &Source::Custom("甲\r乙".into()))
        .unwrap();
    let mut cf = CustomFunctionSpec {
        name: "税込".into(),
        params: vec!["金額".into()],
        formula: "金額 * 2".into(),
        full_access_only: false,
    };
    let cid = ed.add_custom_function(&cf).unwrap();
    let g = file(ed);
    one_form(&g);
    let mut ed = Editor::open(&g).unwrap();
    // A formula that calls it is compiled (finding of the name and of its
    // number of parameters).
    let spec = FieldSpec::calculated("c", DataType::Number, "税込 ( 5 )");
    let c = ed.add_field(t, &spec).unwrap();
    assert_eq!(ed.custom_function_id("税込"), Some(cid));
    assert_eq!(ed.value_list_id("値"), Some(vl));
    assert_eq!(ed.value_lists()[0].source, Source::Custom("甲\r乙".into()));
    ed.rename_table(t, "客").unwrap();
    ed.rename_occurrence(occ, "ヨウ素").unwrap();
    ed.rename_layout(copy, "写し").unwrap();
    ed.set_value_list(vl, "値段", &Source::Custom("丙".into()))
        .unwrap();
    cf.params.clear();
    cf.formula = "1".into();
    ed.delete_field(t, c).unwrap();
    ed.set_custom_function(cid, &cf).unwrap();
    let g = file(ed);
    one_form(&g);
    let read = fmp12::custom_functions::read(&g).unwrap();
    assert_eq!((read[0].name.as_str(), read[0].params.len()), ("税込", 0));
    // One name index entry each, under the name's own key.
    let all = items(&g);
    let index = |cat: &[u32], id: Vec<u8>| -> Vec<Vec<u8>> {
        let ix = at(cat, &[&[1], &[1]]);
        all.iter()
            .filter(|(k, v)| k.full.len() == ix.len() + 1 && k.full.starts_with(&ix) && **v == id)
            .map(|(k, _)| k.full[ix.len()].clone())
            .collect()
    };
    let occ_id = |o: u32| fmstore::tables::id_value(1_065_089 + o - 129).unwrap();
    let id = |n: u32| fmstore::tables::id_value(n).unwrap();
    for (cat, id, name) in [
        (&[3, 17][..], occ_id(to), "客"),
        (&[3, 17], occ_id(occ), "ヨウ素"),
        (&[4], id(l.unwrap()), "客"),
        (&[4], id(copy), "写し"),
        (&[33], id(vl), "値段"),
        (&[16], id(cid), "税込"),
    ] {
        let want = fmstore::tables::collation_key(name).0;
        assert_eq!(index(cat, id), [want], "{name}");
    }
}

/// SCH-06 §2.1: a list that grows past a page is still saved.
#[test]
fn a_long_value_list_is_changed() {
    let mut ed = new();
    let v: Vec<String> = (0..700).map(|i| format!("valeur {i}")).collect();
    let id = ed
        .add_value_list("L", &Source::Custom(v[..200].join("\r")))
        .unwrap();
    let mut ed = again(ed);
    ed.set_value_list(id, "L", &Source::Custom(v.join("\r")))
        .unwrap();
    let g = file(ed);
    one_form(&g);
    let read = fmp12::valuelists::value_lists(&g).unwrap();
    assert_eq!(read[0].source, Source::Custom(v.join("\r")));
    // A list of a field keeps none of them.
    let mut ed = Editor::open(&g).unwrap();
    let (t, to) = (ed.table_id("T").unwrap(), ed.occurrence_id("T").unwrap());
    let f = ed
        .add_field(t, &FieldSpec::new("f", DataType::Text))
        .unwrap();
    let source = Source::Field {
        to,
        field: f,
        second: None,
        second_only: false,
        sort_by_second: false,
        related_from: None,
        resort: None,
    };
    ed.set_value_list(id, "L", &source).unwrap();
    let node = at(&[33, 5, id, 3], &[]);
    assert!(!items(&file(ed)).keys().any(|k| k.full.starts_with(&node)));
}

/// APP-06 §2.1: two lists exchange their names in one go.
#[test]
fn value_lists_exchange_names() {
    let mut ed = new();
    let v = Source::Custom("a".into());
    let ids = ["Un", "Deux"].map(|n| ed.add_value_list(n, &v).unwrap());
    ed.set_value_lists(&[(ids[0], "Deux", &v), (ids[1], "Un", &v)])
        .unwrap();
    assert!(matches!(
        ed.set_value_lists(&[(ids[0], "Trois", &v), (ids[1], "TROIS", &v)]),
        Err(EditError::Exists(_))
    ));
    let g = file(ed);
    let h = fmstore::valuelists::read_value_list_header(g.bytes()).unwrap();
    let names = |n: &str| h.by_name.get(&fmstore::tables::collation_key(n).0).copied();
    assert_eq!((names("Deux"), names("Un")), (Some(ids[0]), Some(ids[1])));
}

/// SCH-06, SCH-07 §2.1: the index `03` is keyed by the identifier; a
/// deletion takes its own entry only, an addition no other's.
#[test]
fn ids_key_the_order_index_of_functions_and_lists() {
    let mut ed = new();
    let spec = |n: &str| CustomFunctionSpec {
        name: n.into(),
        formula: "1".into(),
        ..Default::default()
    };
    let list = Source::Custom("a".into());
    for n in ["A", "B", "C"] {
        ed.add_custom_function(&spec(n)).unwrap();
        ed.add_value_list(n, &list).unwrap();
    }
    ed.delete_custom_function(1).unwrap();
    ed.delete_value_list(1).unwrap();
    ed.add_custom_function(&spec("D")).unwrap();
    ed.add_value_list("D", &list).unwrap();
    let g = file(ed);
    for cat in [16, 33] {
        let all = items(&g);
        let ix = at(&[cat, 1, 3], &[]);
        let keys: Vec<(Vec<u8>, Vec<u8>)> = all
            .iter()
            .filter(|(k, _)| k.kind == ItemKind::Value && k.full.starts_with(&ix))
            .map(|(k, v)| (k.full[3].clone(), v.clone()))
            .collect();
        let want = [2u32, 3, 4].map(|i| (i.to_be_bytes().to_vec(), vec![1, i as u8]));
        assert_eq!(keys, want, "catalog {cat}");
        assert_eq!(value(&g, at(&[cat, 1, 4], &[])), Some(vec![0, 0, 0, 3]));
    }
}

/// SCH-04 §2.1: relationship 129 is `02 80 01` everywhere, and is edited
/// and deleted. Its entry and those of its occurrences say who changed
/// them (§2.6).
#[test]
fn relationship_ids_from_128_on() {
    let mut ed = new();
    let t = ed.table_id("T").unwrap();
    let k = ed
        .add_field(t, &FieldSpec::new("k", DataType::Number))
        .unwrap();
    let a = ed.occurrence_id("T").unwrap();
    let b = ed.add_occurrence(t, "B").unwrap();
    let c = ed.add_occurrence(t, "C").unwrap();
    ed.add_relationship(&RelationshipSpec::equal(a, k, b, k))
        .unwrap();
    // As after 127 more, deleted since.
    let last = vec![vec![3], vec![0xFB], vec![1], vec![0]];
    let g = put(&file(ed), &[(last.clone(), vec![2, 0x80, 0])]);
    let mut ed = Editor::open(&g).unwrap();
    ed.sign("ada", "Admin");
    let mut spec = RelationshipSpec::equal(b, k, c, k);
    let r = ed.add_relationship(&spec).unwrap();
    assert_eq!(r, 129);
    assert!(matches!(
        ed.add_relationship(&RelationshipSpec::equal(a, k, c, k)),
        Err(EditError::Cycle)
    ));
    let check = |g: &File, op: fmp12::graph::JoinOp| {
        assert_eq!(value(g, last.clone()), Some(vec![2, 0x80, 1]));
        let rels = fmstore::relations::read_relationships(g.bytes()).unwrap();
        assert_eq!(rels.rels.keys().copied().collect::<Vec<_>>(), [1, 129]);
        let meta = &rels.rels[&129].meta;
        assert_eq!(
            (meta.user.as_deref(), meta.account.as_deref()),
            (Some("ada"), Some("Admin"))
        );
        let occs = fmstore::occurrences::read_occurrences(g.bytes()).unwrap();
        let o = |o: u32| 1_065_089 + o - 129;
        assert_eq!(occs[&o(b)].relations, [(o(a), 1), (o(c), 129)].into());
        assert_eq!(occs[&o(c)].meta.user.as_deref(), Some("ada"));
        let read = fmp12::graph::relationships(g).unwrap();
        let x = read.iter().find(|x| x.id == 129).unwrap();
        assert_eq!(x.predicates[0].op, op);
    };
    let g = file(ed);
    check(&g, fmp12::graph::JoinOp::Equal);
    let mut ed = Editor::open(&g).unwrap();
    ed.sign("ada", "Admin");
    spec.predicates = vec![Predicate {
        op: fmp12::graph::JoinOp::NotEqual,
        left_field: k,
        right_field: k,
    }];
    ed.set_relationship(r, &spec).unwrap();
    let g = file(ed);
    check(&g, fmp12::graph::JoinOp::NotEqual);
    let mut ed = Editor::open(&g).unwrap();
    ed.delete_relationship(r).unwrap();
    let rels = fmstore::relations::read_relationships(file(ed).bytes()).unwrap();
    assert_eq!(rels.rels.keys().copied().collect::<Vec<_>>(), [1]);
}

/// SCH-01 §2.3: names that differ only by the case of an accented letter
/// are the same; tabs, line breaks and outer spaces are not stored.
#[test]
fn names_are_cleaned_and_unique_whatever_the_case() {
    let mut ed = new();
    let t = ed.table_id("T").unwrap();
    let to = ed.occurrence_id("T").unwrap();
    ed.add_occurrence(t, "Été").unwrap();
    let taken = |r: Result<(), EditError>| assert!(matches!(r, Err(EditError::Exists(_))));
    taken(ed.add_occurrence(t, "été").map(drop));
    taken(ed.rename_occurrence(to, "été"));
    assert!(ed.rename_occurrence(to, &"n".repeat(101)).is_err());
    ed.rename_occurrence(to, " a\tb ").unwrap();
    assert_eq!(ed.occurrence_id("a b"), Some(to));
    let cf = |n: &str| CustomFunctionSpec {
        name: n.into(),
        formula: "1".into(),
        ..Default::default()
    };
    let id = ed.add_custom_function(&cf("Écho")).unwrap();
    taken(ed.add_custom_function(&cf("écho")).map(drop));
    // Its own name, in another case.
    ed.set_custom_function(id, &cf("écho")).unwrap();
    let mut s = FieldSpec::new(" t\tx", DataType::Text);
    let f = ed.add_field(t, &s).unwrap();
    assert_eq!(field(&file(ed), t, f).name, "t x");
    let mut ed = new();
    let f = ed
        .add_field(t, &FieldSpec::new("y", DataType::Text))
        .unwrap();
    s.validation.not_empty = true;
    ed.set_field(t, f, &s).unwrap();
    let g = file(ed);
    assert_eq!(field(&g, t, f).name, "t x");
    let types = fmstore::fields::read_fields(g.bytes(), t).unwrap().types;
    let want = fmp12::collate::field_type_key(1, 1, false, "t x").unwrap();
    assert_eq!(types.into_iter().collect::<Vec<_>>(), [(want, f)]);
}

/// SCH-02 F2: one name and one type index entry after a rename, also of an
/// accented name FileMaker indexed; and one modification for one change.
#[test]
fn a_renamed_field_leaves_no_index_entry() {
    let mut ed = new();
    let t = ed.table_id("T").unwrap();
    let mut s = FieldSpec::new("Creepar", DataType::Text);
    s.storage.global = true;
    let f = ed.add_field(t, &s).unwrap();
    let count = |ed: Editor| {
        let g = file(ed);
        let c = fmstore::fields::read_fields(g.bytes(), t).unwrap();
        (g, c.fields[&f].meta.count, c)
    };
    let (g, n, _) = count(ed);
    assert_eq!(n, Some(1));
    // FileMaker's key of `Créé par`, with accent weights.
    let own = fmp12::collate::name_key("Créé par").unwrap();
    let ix = at(&[t, 3, 1, 1], &[&own]);
    let mut ed = Editor::open(&put(&g, &[(ix, vec![1, f as u8])])).unwrap();
    ed.rename_field(t, f, "Auteur").unwrap();
    let (g, n, c) = count(ed);
    assert_eq!(n, Some(2));
    assert_eq!((c.names.len(), c.types.len()), (1, 1), "{c:?}");
    // The name and an option together.
    let mut ed = Editor::open(&g).unwrap();
    s.name = "Auteurs".into();
    s.validation.not_empty = true;
    ed.set_field(t, f, &s).unwrap();
    let (_, n, c) = count(ed);
    assert_eq!((n, c.names.len(), c.types.len()), (Some(3), 1, 1));
}

/// FND-06 §2.2: a restarting running total and an individual total as
/// FileMaker stores them survive OK, and are copied.
#[test]
fn summary_options_survive_ok() {
    let mut ed = new();
    let t = ed.table_id("T").unwrap();
    let mut add = |s: &FieldSpec| ed.add_field(t, s).unwrap();
    let n = add(&FieldSpec::new("n", DataType::Number));
    let k = add(&FieldSpec::new("k", DataType::Number));
    let m = add(&FieldSpec::new("m", DataType::Number));
    let s = add(&FieldSpec::summary("s", SummaryOp::Total, n));
    let li = add(&FieldSpec::summary("li", SummaryOp::List, n));
    let g = file(ed);
    // Liste de: a text.
    assert_eq!(field(&g, t, li).options[..2], [3, 1]);
    assert_eq!(field(&g, t, s).options[..2], [3, 2]);
    let slot = |f: u32| vec![2, 1, f as u8, 0, 0, 0, 0, 1];
    let head = [2, 1, 0, 0, 0, 0xFE];
    let ctx = [4, 3, 0xD0, 0, 1, 0];
    let none = [2, 1, 0, 0, 0, 0];
    let srr = [&[1, 0x14][..], &head, &slot(n), &ctx, &slot(k)].concat();
    let spi = [&[1, 0x02][..], &head, &slot(n), &none, &slot(0)].concat();
    for (bytes, by, one) in [(srr, Some(k), false), (spi, None, true)] {
        let g = put(&g, &[(entry(t, s, 9), bytes.clone())]);
        let mut ed = Editor::open(&g).unwrap();
        let spec = ed.field_spec(t, s).unwrap();
        let FieldType::Summary { by: read, .. } = spec.field_type else {
            panic!("{spec:?}")
        };
        assert_eq!((read, spec.repetitions_individually), (by, one));
        ed.set_field(t, s, &spec).unwrap();
        let mut copy = spec.clone();
        copy.name = "copy".into();
        let c = ed.add_field(t, &copy).unwrap();
        assert_eq!(ed.field_spec(t, c).unwrap(), copy);
        // Another group field, and back to none.
        copy.name = "s".into();
        if let FieldType::Summary { by: b, .. } = &mut copy.field_type
            && b.is_some()
        {
            *b = Some(m);
        }
        let ok = file(ed);
        assert_eq!(value(&ok, entry(t, s, 9)), Some(bytes.clone()));
        assert_eq!(value(&ok, entry(t, c, 9)).unwrap()[1], bytes[1]);
        let mut ed = Editor::open(&ok).unwrap();
        ed.set_field(t, s, &copy).unwrap();
        assert_eq!(again(ed).field_spec(t, s).unwrap(), copy);
    }
}

/// CAL-42b §2.1 shape E: a calculation that has no text is never dropped:
/// the options are refused, the field is still renamed.
#[test]
fn an_unreadable_calculation_is_kept() {
    let mut ed = new();
    let t = ed.table_id("T").unwrap();
    let mut s = FieldSpec::new("a", DataType::Text);
    s.auto_enter.calculation = Some("Get ( UUID )".into());
    let f = ed.add_field(t, &s).unwrap();
    let tokens = at(&[t, 3, 5, f, 5], &[&[5]]);
    let plug = vec![0x1D, 0, 0, 0x15, 0x12, 0x34, 0x56, 0x78, 0, 1];
    let g = put(&file(ed), &[(tokens.clone(), plug.clone())]);
    let mut ed = Editor::open(&g).unwrap();
    let e = ed.field_spec(t, f).unwrap_err();
    assert!(matches!(e, EditError::Invalid(_)), "{e}");
    ed.rename_field(t, f, "b").unwrap();
    let g = file(ed);
    assert_eq!(field(&g, t, f).name, "b");
    assert_eq!(value(&g, tokens), Some(plug));
}

/// CAL-03 §2.2 (D04, X02), REC-02 §2.4: a calculation on a related field,
/// an unstored calculation or a summary is unstored, asked or not; so are
/// those that use a field made global later.
#[test]
fn calculations_that_cannot_be_stored() {
    let mut ed = new();
    let t = ed.table_id("T").unwrap();
    let to = ed.occurrence_id("T").unwrap();
    let k = ed
        .add_field(t, &FieldSpec::new("k", DataType::Number))
        .unwrap();
    let other = ed.add_occurrence(t, "C").unwrap();
    ed.add_relationship(&RelationshipSpec::equal(to, k, other, k))
        .unwrap();
    ed.add_field(t, &FieldSpec::summary("sum", SummaryOp::Total, k))
        .unwrap();
    let mut calc = |name: &str, formula: &str| {
        let mut s = FieldSpec::calculated(name, DataType::Number, formula);
        s.storage.indexing = Indexing::Minimal;
        ed.add_field(t, &s).unwrap()
    };
    let own = calc("own", "k + 1");
    let own2 = calc("own2", "own + 1");
    let free = calc("free", "1 + 1");
    let unstored = [
        calc("rel", "Count ( C::k )"),
        calc("trans", "rel + 1"),
        calc("trans2", "trans + 1"),
        calc("onsum", "sum + 1"),
    ];
    let g = file(ed);
    for f in unstored {
        assert_eq!(w4(&g, t, f) & 0xA002, 0x0002, "{f}");
    }
    for f in [own, own2, free] {
        assert_eq!(w4(&g, t, f) & 0xA002, 0x8000, "{f}");
    }
    let mut ed = Editor::open(&g).unwrap();
    let mut s = ed.field_spec(t, k).unwrap();
    s.storage.global = true;
    ed.set_field(t, k, &s).unwrap();
    let g = file(ed);
    for f in [own, own2] {
        assert_eq!(w4(&g, t, f) & 0xA002, 0x0002, "{f}");
    }
    assert_eq!(w4(&g, t, free) & 0xA002, 0x8000);
}

/// CAL-03 §2.5, D01: refused at creation, accepted in a change.
#[test]
fn a_new_calculation_cannot_name_itself() {
    let mut ed = new();
    let t = ed.table_id("T").unwrap();
    let mut s = FieldSpec::calculated("sSelf", DataType::Number, "sSelf + 1");
    let Err(EditError::Calc(e)) = ed.add_field(t, &s) else {
        panic!("accepted")
    };
    assert_eq!(e.message, "La rubrique indiquée est introuvable.");
    assert_eq!(ed.field_id(t, "sSelf"), None);
    s.field_type = FieldSpec::calculated("", DataType::Number, "1").field_type;
    let f = ed.add_field(t, &s).unwrap();
    let s = FieldSpec::calculated("sSelf", DataType::Number, "sSelf + 1");
    ed.set_field(t, f, &s).unwrap();
}

/// LAY-01 §2.3: a new layout has the default parts and nothing of the
/// others: not a folder's flags, not a report's parts, not the triggers.
#[test]
fn a_new_layout_copies_no_other() {
    use fmp12::save::AUTHOR;
    let ed = new();
    let to = ed.occurrence_id("T").unwrap();
    let g = file(ed);
    let mut b = g.bytes().to_vec();
    let (folder, _) =
        fmstore::layouts::create_layout_folder(&mut b, "D", None, AUTHOR, Default::default())
            .unwrap();
    let g = File::from_bytes(b).unwrap();
    let first = fmp12::layouts::layouts(&g)
        .unwrap()
        .iter()
        .map(|l| l.id)
        .find(|l| *l < folder)
        .unwrap();
    // The only layout has triggers and a title header (part 0)…
    let parts = [fmstore::layouts::Part::new(0, 0.0, 50.0)];
    let mut b = g.bytes().to_vec();
    fmstore::layouts::set_parts(&mut b, first, &parts, AUTHOR, Default::default()).unwrap();
    let g = File::from_bytes(b).unwrap();
    let g = put(
        &g,
        &[
            (at(&[4, 5, first, 0x30], &[&[1]]), vec![1, 2, 3]),
            (at(&[4, 1, 7, first], &[&[0x30]]), vec![0, 0, 0, 1]),
        ],
    );
    let mut ed = Editor::open(&g).unwrap();
    let a = ed.new_layout(to, "A").unwrap();
    let (_, _, made) = ed.add_table("T2").unwrap();
    // … then the folder is the first entry.
    ed.delete_layout(first).unwrap();
    let c = ed.new_layout(to, "A").unwrap();
    let g = file(ed);
    let read = fmstore::layouts::read_layouts(g.bytes()).unwrap();
    for l in [a, made.unwrap(), c] {
        let e = &read[&l];
        assert_eq!(e.kind(), fmstore::layouts::Kind::Layout);
        let want = fmstore::layouts::default_parts(fmstore::layouts::NewKind::Form);
        assert_eq!(e.parts.as_ref().map(Vec::len), Some(want.len()));
        assert_eq!(value(&g, at(&[4, 1, 7, l], &[&[0x30]])), Some(vec![0; 4]));
        let node = at(&[4, 5, l, 0x30], &[]);
        assert!(!items(&g).keys().any(|k| k.full.starts_with(&node)));
    }
    let shown = fmp12::layouts::layouts(&g).unwrap();
    let l = shown.iter().find(|l| l.id == c).unwrap();
    assert_eq!(
        (l.name.as_str(), l.table_occurrence & 0xFFF),
        ("A", to.into())
    );
    // Both layouts named `A` are in the name index.
    let ix = at(&[4, 1, 1], &[]);
    let ids: Vec<Vec<u8>> = items(&g)
        .into_iter()
        .filter(|(k, _)| k.kind == ItemKind::Value && k.full.starts_with(&ix))
        .map(|(_, v)| v)
        .collect();
    assert!(ids.contains(&vec![1, a as u8]) && ids.contains(&vec![1, c as u8]));
}

/// LAY-07 §2.5: the view settings (`F1`) are the copy's too.
#[test]
fn a_duplicated_layout_keeps_its_setup() {
    let g = file(new());
    let l = fmp12::layouts::layouts(&g).unwrap()[0].id;
    let f1 = vec![0, 0, 0, 0x0F, 0x18, 0xF3, 0x0A, 0x21];
    let g = put(
        &g,
        &[
            (at(&[4, 5, l], &[&[0xF1]]), f1.clone()),
            (at(&[4, 1, 7, l], &[&[0xF1]]), f1.clone()),
        ],
    );
    let mut ed = Editor::open(&g).unwrap();
    let c = ed.duplicate_layout(l, "copie").unwrap();
    let g = file(ed);
    assert_eq!(value(&g, at(&[4, 5, c], &[&[0xF1]])), Some(f1.clone()));
    assert_eq!(value(&g, at(&[4, 1, 7, c], &[&[0xF1]])), Some(f1));
}

/// SCH-03 §2.6: OK on a field of a table with records keeps its indexing
/// and its index; another indexing is built from the records.
#[test]
fn the_index_of_a_table_with_records() {
    let mut ed = new();
    let t = ed.table_id("T").unwrap();
    let mut s = FieldSpec::new("Code", DataType::Text);
    s.storage.indexing = Indexing::All;
    s.storage.auto_index = false;
    let f = ed.add_field(t, &s).unwrap();
    let g = file(ed);
    let recs: Records = (1..4)
        .map(|r| (r, [(f, format!("mot {r}"))].into()))
        .collect();
    let g = File::from_bytes(fmp12::save::save_records(&g, &[(t, recs)].into()).unwrap()).unwrap();
    assert_eq!(w4(&g, t, f) & 0xE000, 0xE000);
    let sound = |g: &File, f: u32, want: u16| {
        assert_eq!(w4(g, t, f) & 0xE000, want);
        let id = u16::try_from(f).unwrap();
        let lang = field(g, t, f).store_options().index_lang().lang().unwrap();
        let d = fmstore::index::verify_index(g.bytes(), t, id, lang).unwrap();
        assert!(d.is_empty(), "{d:?}");
    };
    sound(&g, f, 0xE000);
    let mut ed = Editor::open(&g).unwrap();
    s.validation.not_empty = true;
    ed.set_field(t, f, &s).unwrap();
    let g = file(ed);
    sound(&g, f, 0xE000);
    let mut ed = Editor::open(&g).unwrap();
    s.storage.indexing = Indexing::Minimal;
    ed.set_field(t, f, &s).unwrap();
    let mut other = FieldSpec::new("Autre", DataType::Text);
    other.validation.existing = true;
    let o = ed.add_field(t, &other).unwrap();
    let g = file(ed);
    sound(&g, f, 0xC000);
    // SCH-03 O20: an existing value needs the index.
    sound(&g, o, 0x8000);
}

/// SCH-03 §2.1 W3: a copied field keeps its index language; one can be
/// asked for.
#[test]
fn the_index_language_is_an_option() {
    let mut ed = new();
    let t = ed.table_id("T").unwrap();
    let mut s = FieldSpec::new("cle", DataType::Text);
    s.index_language = Some(2);
    let f = ed.add_field(t, &s).unwrap();
    let plain = ed
        .add_field(t, &FieldSpec::new("p", DataType::Text))
        .unwrap();
    let mut copy = ed.field_spec(t, f).unwrap();
    assert_eq!(copy, s);
    copy.name = "copie".into();
    let c = ed.add_field(t, &copy).unwrap();
    // Not said: kept.
    s.index_language = None;
    s.comment = "x".into();
    s.validation.not_empty = true;
    ed.set_field(t, f, &s).unwrap();
    assert_eq!(ed.field_spec(t, plain).unwrap().index_language, None);
    let g = file(ed);
    for f in [f, c] {
        assert_eq!(field(&g, t, f).options[4..8], [0, 0, 0, 2]);
    }
}

/// SCH-03 §2.2 `0C`, REC-06 V00: OK writes it, 1 when emptied; it stays
/// when the serial is unticked or the field becomes a calculation.
#[test]
fn the_next_serial_value_is_kept() {
    let mut ed = new();
    let t = ed.table_id("T").unwrap();
    let next = |ed: Editor, f: u32| {
        let g = file(ed);
        let v = value(&g, entry(t, f, 0x0C)).map(|v| fmp12::text(&v));
        (Editor::open(&g).unwrap(), v)
    };
    let mut s = FieldSpec::new("n", DataType::Number);
    s.auto_enter.serial = Some(String::new());
    let f = ed.add_field(t, &s).unwrap();
    let (mut ed, v) = next(ed, f);
    assert_eq!(v.as_deref(), Some("1"));
    ed.set_next_serial(t, f, "57");
    s.auto_enter.serial = None;
    ed.set_field(t, f, &s).unwrap();
    let (mut ed, v) = next(ed, f);
    assert_eq!(v.as_deref(), Some("57"));
    // SCH-02 K03, and `FB` for the change of kind (§2.9).
    s.field_type = FieldSpec::calculated("", DataType::Number, "1").field_type;
    ed.set_field(t, f, &s).unwrap();
    let g = file(ed);
    assert_eq!(value(&g, entry(t, f, 0xFB)), Some(vec![1, 1]));
    let (mut ed, v) = next(Editor::open(&g).unwrap(), f);
    assert_eq!(v.as_deref(), Some("57"));
    // A field without a serial, its options confirmed.
    let p = ed
        .add_field(t, &FieldSpec::new("p", DataType::Text))
        .unwrap();
    let mut s = ed.field_spec(t, p).unwrap();
    s.validation.not_empty = true;
    ed.set_field(t, p, &s).unwrap();
    s.auto_enter.serial = Some(String::new());
    let (mut ed, v) = next(ed, p);
    assert_eq!(v.as_deref(), Some("1"));
    // REC-06 V03: emptied by a script, present with 0 bytes.
    ed.set_next_serial(t, p, "");
    let (mut ed, v) = next(ed, p);
    assert_eq!(v.as_deref(), Some(""));
    // REC-06 §2.2, SCH-03 §2.1: out of range, nothing changed.
    s.auto_enter.serial = Some("1".into());
    for (inc, max) in [(32768, None), (1, Some(65536))] {
        s.auto_enter.serial_increment = inc;
        s.validation.max_chars = max;
        assert!(ed.set_field(t, p, &s).is_err());
    }
    s.auto_enter.serial_increment = 32767;
    s.validation.max_chars = Some(65535);
    ed.set_field(t, p, &s).unwrap();
    assert_eq!(ed.field_spec(t, p).unwrap(), s);
}

/// SCH-02 §2.9: text to container sets `FB`.
#[test]
fn a_change_to_container_sets_fb() {
    let mut ed = new();
    let t = ed.table_id("T").unwrap();
    let mut s = FieldSpec::new("f", DataType::Text);
    let f = ed.add_field(t, &s).unwrap();
    s.data_type = DataType::Container;
    ed.set_field(t, f, &s).unwrap();
    let g = file(ed);
    assert_eq!(value(&g, entry(t, f, 0xFB)), Some(vec![1, 1]));
}

/// SCH-01 §2.5: only the case of a table's name changes: its occurrence
/// and its layout follow.
#[test]
fn a_change_of_case_renames_the_layout() {
    let mut ed = new();
    let (t, _, l) = ed.add_table("clients").unwrap();
    ed.rename_table(t, "Clients").unwrap();
    let g = file(ed);
    let lays = fmp12::layouts::layouts(&g).unwrap();
    let name = &lays.iter().find(|x| Some(x.id) == l).unwrap().name;
    assert_eq!(name, "Clients");
}

/// An option of a global field leaves a calculation that uses it, and is
/// stored all the same, as it is; and two fields BaseCraft let have one
/// name in two cases can still be edited.
#[test]
fn an_option_leaves_the_other_fields_alone() {
    let mut ed = new();
    let t = ed.table_id("T").unwrap();
    let mut g = FieldSpec::new("é", DataType::Number);
    g.storage.global = true;
    let f = ed.add_field(t, &g).unwrap();
    let mut s = FieldSpec::calculated("c", DataType::Number, "é + 1");
    s.storage.indexing = Indexing::All;
    let c = ed.add_field(t, &s).unwrap();
    let x = ed
        .add_field(t, &FieldSpec::new("x", DataType::Text))
        .unwrap();
    let file0 = file(ed);
    let mut def = field(&file0, t, c).options;
    def[8..10].copy_from_slice(&[0x80, 0]);
    let accented = fmstore::text::encode_text("É");
    let file0 = put(
        &file0,
        &[(entry(t, c, 2), def.clone()), (entry(t, x, 0x10), accented)],
    );
    let mut ed = Editor::open(&file0).unwrap();
    for f in [f, x] {
        let mut s = ed.field_spec(t, f).unwrap();
        s.validation.not_empty = true;
        ed.set_field(t, f, &s).unwrap();
    }
    assert_eq!(field(&file(ed), t, c).options, def);
}

/// STO-04 §2.4: a font's name stored as a node is read, and its face.
#[test]
fn a_font_name_stored_as_a_node_is_read() {
    let mut b = file(new()).bytes().to_vec();
    let name = "ヒラギノ角ゴ";
    let face = Some("HiraKakuProN-W3");
    let id = fmstore::themes::ensure_font(&mut b, name, face, Default::default()).unwrap();
    let f = File::from_bytes(b).unwrap();
    let fonts = fmp12::theme::fonts(&f).unwrap();
    assert!(fonts.values().any(|n| n == name), "{fonts:?}");
    let themes = fmp12::theme::themes(&f).unwrap();
    assert!(
        themes
            .iter()
            .all(|t| *t.fonts == fonts && !t.name.is_empty())
    );
    let named =
        |t: &fmp12::theme::Theme| t.faces.get(&(u32::from(id) + 128)).map(String::as_str) == face;
    assert!(!themes.is_empty() && themes.iter().all(named));
}

/// STO-04 §2.4: a user name that is not Latin is a node, in the layouts a
/// renamed table leaves alone too.
#[test]
fn a_change_signed_in_another_script_has_one_form() {
    let mut ed = new();
    let t = ed.table_id("T").unwrap();
    let other = ed.add_table("U").unwrap().1;
    let l = ed.new_layout(other, "T").unwrap();
    let g = file(ed);
    let mut ed = Editor::open(&g).unwrap();
    ed.sign("山田", "Admin");
    ed.rename_table(t, "V").unwrap();
    let out = file(ed);
    one_form(&out);
    let user = |f: &File| {
        fmstore::layouts::read_layouts(f.bytes()).unwrap()[&l]
            .meta
            .clone()
    };
    assert_eq!(user(&out), user(&g));
    let tables = fmstore::tables::read_catalog(out.bytes(), &fmstore::tables::TABLES).unwrap();
    let e = tables.entries.values().find(|e| e.name == "V").unwrap();
    assert_eq!(e.meta.user.as_deref(), Some("山田"));
}
