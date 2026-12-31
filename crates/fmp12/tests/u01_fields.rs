//! Editing one option of a field leaves its formulas, their contexts, their
//! dependencies and its references as FileMaker wrote them (SCH-D2 R3,
//! SCH-D4 R5 and R16).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use fmp12::File;
use fmp12::schema::{DataType, Lookup, NoMatch, SummaryOp};
use fmp12::schema_edit::{Editor, FieldSpec, FieldType, RelationshipSpec};
use fmp12::write::Entry;

type Path = Vec<Vec<u8>>;

fn to(id: u32) -> Vec<u8> {
    let [hi, lo] = (id as u16 - 128).to_be_bytes();
    vec![0xD0, hi, lo]
}

fn table(id: u32) -> Vec<u8> {
    vec![0x80, id as u8 - 128]
}

/// `[t].[3].[5].[f].[k]`, a formula of a field.
fn formula(t: u32, f: u32, k: u8) -> Path {
    vec![table(t), vec![3], vec![5], vec![f as u8], vec![k]]
}

/// `[t].[3].[1].[14].[FB].[f]`.
fn lookup_node(t: u32, f: u32) -> Path {
    vec![
        table(t),
        vec![3],
        vec![1],
        vec![14],
        vec![0xFB],
        vec![f as u8],
    ]
}

/// `[t].[3].[1].[14].[FFF0 / FFF1].[f]`.
fn list(t: u32, d: u8, f: u32) -> Path {
    vec![
        table(t),
        vec![3],
        vec![1],
        vec![14],
        vec![0xFF, d],
        vec![f as u8],
    ]
}

fn entries(b: Vec<u8>) -> Vec<Entry> {
    fmp12::write::entries(&File::from_bytes(b).unwrap()).unwrap()
}

fn items(es: &[Entry], at: &Path) -> Vec<Vec<u8>> {
    let under = es.iter().filter(|e| e.path.starts_with(at));
    under.map(|e| e.item.clone()).collect()
}

struct Shop {
    ed: Editor,
    clients: u32,
    name: u32,
    invoices: u32,
    first: u32,
    second: u32,
    client_id: u32,
}

/// Clients and Invoices, each with two occurrences, related `=` on the
/// client's number between the first ones and between the second ones.
fn shop() -> Shop {
    let file = File::from_bytes(fmp12::schema_edit::new_file("Clients").unwrap()).unwrap();
    let mut ed = Editor::open(&file).unwrap();
    let c = ed.table_id("Clients").unwrap();
    let id = ed
        .add_field(c, &FieldSpec::new("Id", DataType::Number))
        .unwrap();
    let name = ed
        .add_field(c, &FieldSpec::new("Name", DataType::Text))
        .unwrap();
    let (invoices, first, _) = ed.add_table("Invoices").unwrap();
    let client_id = ed
        .add_field(invoices, &FieldSpec::new("ClientId", DataType::Number))
        .unwrap();
    let clients = ed.occurrence_id("Clients").unwrap();
    let clients2 = ed.add_occurrence(c, "Clients 2").unwrap();
    let second = ed.add_occurrence(invoices, "Invoices 2").unwrap();
    for (a, b) in [(clients, first), (clients2, second)] {
        ed.add_relationship(&RelationshipSpec::equal(a, id, b, client_id))
            .unwrap();
    }
    Shop {
        ed,
        clients,
        name,
        invoices,
        first,
        second,
        client_id,
    }
}

/// A file with the entries `change` made of those of `ed`.
fn edited(ed: Editor, change: impl FnOnce(&mut Vec<Entry>)) -> File {
    let b = ed.finish().unwrap();
    let file = File::from_bytes(b).unwrap();
    let mut es = fmp12::write::entries_to_rewrite(&file).unwrap();
    change(&mut es);
    fmp12::write::sort(&mut es);
    let b = fmp12::write::build(&file.bytes()[..fmp12::SECTOR], &es).unwrap();
    File::from_bytes(b).unwrap()
}

/// The formulas at `keys` of field `f`, moved to the context `s.second`.
fn from_second(s: Shop, f: u32, keys: &[u8]) -> File {
    let (t, a, b) = (s.invoices, to(s.first), to(s.second));
    edited(s.ed, |es| {
        for k in keys {
            let p = formula(t, f, *k);
            let e = es
                .iter_mut()
                .find(|e| e.path == p && e.item.ends_with(&a))
                .unwrap();
            let n = e.item.len() - 3;
            e.item[n..].copy_from_slice(&b);
        }
    })
}

/// ded2:30.
#[test]
fn an_option_keeps_the_context_of_each_formula() {
    let mut s = shop();
    let mut spec = FieldSpec::new("City", DataType::Text);
    spec.auto_enter.calculation = Some("Clients 2::Name".into());
    spec.validation.calculation = Some("Clients 2::Name ≠ \"\"".into());
    spec.validation.message = Some("\"No \" & Clients 2::Name".into());
    let f = s.ed.add_field(s.invoices, &spec).unwrap();
    let (t, second, first) = (s.invoices, to(s.second), to(s.first));
    let file = from_second(s, f, &[5, 25, 32]);
    let was = entries(file.bytes().to_vec());

    let mut ed = Editor::open(&file).unwrap();
    let mut spec = ed.field_spec(t, f).unwrap();
    spec.validation.not_empty = true;
    ed.set_field(t, f, &spec).unwrap();
    // A formula the field did not have starts from the first occurrence.
    let mut new = FieldSpec::new("New", DataType::Text);
    new.auto_enter.calculation = Some("Clients::Name".into());
    let g = ed.add_field(t, &new).unwrap();
    let now = entries(ed.finish().unwrap());
    for k in [5, 25, 32] {
        let p = formula(t, f, k);
        assert_eq!(items(&now, &p), items(&was, &p), "formula {k}");
        assert!(items(&now, &p).iter().any(|i| i.ends_with(&second)));
    }
    let p = formula(t, g, 5);
    assert!(items(&now, &p).iter().any(|i| i.ends_with(&first)));
}

/// ded2:82: the nodes and the direct lists FileMaker finds the match fields
/// and the related fields of a formula from.
#[test]
fn an_option_keeps_what_ties_a_formula_to_its_match_field() {
    let mut s = shop();
    let mut spec = FieldSpec::new("City", DataType::Text);
    spec.auto_enter.calculation = Some("Clients::Name & ClientId".into());
    spec.auto_enter.replace_existing = true;
    let t = s.invoices;
    let f = s.ed.add_field(t, &spec).unwrap();
    let node = lookup_node(t, f);
    let deps = list(t, 0xF0, f);
    let (first, clients, name) = (s.first, s.clients, s.name);
    let file = edited(s.ed, |es| {
        for n in 4..=8 {
            let mut p = node.clone();
            p.extend([to(first), to(clients)]);
            p.truncate(n);
            es.retain(|e| e.path != p || e.item != [0x80]);
            es.push(Entry {
                path: p,
                item: vec![0x80],
            });
        }
        // `00 03 D0 hi lo 02 01 <field>` = 01.
        let key = [vec![0, 3], to(clients), vec![2, 1, name as u8]].concat();
        es.push(Entry {
            path: deps.clone(),
            item: fmp12::write::encode(&fmp12::write::Item::KvLong { key, data: vec![1] }),
        });
    });
    let was = entries(file.bytes().to_vec());
    assert_eq!(items(&was, &node).len(), 3);

    let mut ed = Editor::open(&file).unwrap();
    let mut spec = ed.field_spec(t, f).unwrap();
    spec.validation.not_empty = true;
    ed.set_field(t, f, &spec).unwrap();
    let kept = File::from_bytes(ed.finish().unwrap()).unwrap();
    let now = entries(kept.bytes().to_vec());
    assert_eq!(items(&now, &node), items(&was, &node));
    assert_eq!(items(&now, &deps), items(&was, &deps));

    // Another formula: nothing of the old one stays.
    let mut ed = Editor::open(&kept).unwrap();
    spec.auto_enter.calculation = Some("ClientId".into());
    ed.set_field(t, f, &spec).unwrap();
    let now = entries(ed.finish().unwrap());
    assert!(items(&now, &node).is_empty());
    assert_ne!(items(&now, &deps), items(&was, &deps));
}

/// A lookup or a summary that did not change keeps its bytes, also those
/// BaseCraft does not read; one that changed is written.
#[test]
fn an_option_keeps_the_references_it_does_not_change() {
    let mut s = shop();
    let t = s.invoices;
    let mut spec = FieldSpec::new("Town", DataType::Text);
    spec.auto_enter.lookup = Some(Lookup {
        context: s.first,
        from: s.clients,
        field: s.name,
        no_match: NoMatch::DontCopy,
        copy_empty: false,
    });
    let f = s.ed.add_field(t, &spec).unwrap();
    let total = FieldSpec {
        field_type: FieldType::Summary {
            op: SummaryOp::FractionOfTotal,
            field: s.client_id,
            running: false,
            by: Some(s.client_id),
        },
        ..FieldSpec::summary("Share", SummaryOp::FractionOfTotal, s.client_id)
    };
    let g = s.ed.add_field(t, &total).unwrap();
    // The last byte of the lookup (not read), and the summary's second
    // field through the other occurrence.
    let field = |f: u32| -> Path { vec![table(t), vec![3], vec![5], vec![f as u8]] };
    let (first, second) = (to(s.first), to(s.second));
    let from = to(s.clients);
    let has = |e: &Entry, b: &Vec<u8>| e.item.windows(3).any(|w| w == &b[..]);
    let file = edited(s.ed, |es| {
        let e = es
            .iter_mut()
            .find(|e| e.path == field(f) && has(e, &from))
            .unwrap();
        *e.item.last_mut().unwrap() = 0x5A;
        let e = es
            .iter_mut()
            .find(|e| e.path == field(g) && has(e, &first))
            .unwrap();
        let at = e.item.windows(3).position(|w| w == first).unwrap();
        e.item[at..at + 3].copy_from_slice(&second);
    });
    let mut ed = Editor::open(&file).unwrap();
    for (f, not_empty) in [(f, true), (g, false)] {
        let mut spec = ed.field_spec(t, f).unwrap();
        spec.validation.not_empty = not_empty;
        ed.set_field(t, f, &spec).unwrap();
    }
    let now = entries(ed.finish().unwrap());
    let block = |f: u32, b: &Vec<u8>| {
        let mut e = now.iter().filter(|e| e.path == field(f));
        e.find(|e| has(e, b)).unwrap().item.clone()
    };
    assert_eq!(block(f, &from).last(), Some(&0x5A));
    assert!(block(g, &second).len() > 10);
}

/// The direct lists of a formula, a summary and a validation are where
/// FileMaker reads them (SCH-02 K05, SCH-03 O36: `0E/FFF0/<field>`), and a
/// list BaseCraft 0.1.4 misplaced goes when its field is written.
#[test]
fn direct_lists_are_in_their_place() {
    let mut s = shop();
    let (t, id) = (s.invoices, s.client_id);
    let mut calc = FieldSpec::calculated("Twice", DataType::Number, "ClientId * 2");
    let f = s.ed.add_field(t, &calc).unwrap();
    let mut checked = FieldSpec::new("Checked", DataType::Number);
    checked.validation.calculation = Some("ClientId > 0".into());
    let g = s.ed.add_field(t, &checked).unwrap();
    let count = FieldSpec::summary("Count", SummaryOp::Count, id);
    let h = s.ed.add_field(t, &count).unwrap();
    let misplaced = |f: u32| {
        let mut p = list(t, 0xF0, f);
        p[4] = vec![0xC0, 0x3F, 0xF0];
        p
    };
    // ID = 01 (read by a formula), 00 (summarized).
    let key = |v: u8| vec![0x01, id as u8, v];
    let ok = |es: &[Entry]| {
        assert!(items(es, &list(t, 0xF0, f)).contains(&key(1)));
        assert!(items(es, &list(t, 0xF1, g)).contains(&key(1)));
        assert!(items(es, &list(t, 0xF0, h)).contains(&key(0)));
        assert!(items(es, &misplaced(f)).is_empty());
    };
    // As 0.1.4 wrote it: the list in the other place, only `FF00` here.
    let file = edited(s.ed, |es| {
        ok(es);
        let at = list(t, 0xF0, f);
        for e in es.iter_mut().filter(|e| e.path == at && e.item == key(1)) {
            e.path = misplaced(f);
        }
        for n in 5..=6 {
            es.push(Entry {
                path: misplaced(f)[..n].to_vec(),
                item: vec![0x80],
            });
        }
    });
    let mut ed = Editor::open(&file).unwrap();
    calc = ed.field_spec(t, f).unwrap();
    ed.set_field(t, f, &calc).unwrap();
    ok(&entries(ed.finish().unwrap()));
}

/// CAL-03 §2.2: a field made global makes a calculation that uses it
/// unstored, also where BaseCraft 0.1.4 misplaced that calculation's list.
#[test]
fn a_misplaced_list_still_ties_a_calculation_to_its_field() {
    let mut s = shop();
    let (t, id) = (s.invoices, s.client_id);
    let calc = FieldSpec::calculated("Twice", DataType::Number, "ClientId * 2");
    let f = s.ed.add_field(t, &calc).unwrap();
    let mut to = list(t, 0xF0, f);
    to[4] = vec![0xC0, 0x3F, 0xF0];
    let file = edited(s.ed, |es| {
        let at = list(t, 0xF0, f);
        for e in es.iter_mut().filter(|e| e.path == at) {
            e.path = to.clone();
        }
        es.push(Entry {
            path: to[..5].to_vec(),
            item: vec![0x80],
        });
    });
    let mut ed = Editor::open(&file).unwrap();
    let mut spec = ed.field_spec(t, id).unwrap();
    spec.storage.global = true;
    ed.set_field(t, id, &spec).unwrap();
    let FieldType::Calculated { stored, .. } = ed.field_spec(t, f).unwrap().field_type else {
        panic!("no calculation")
    };
    assert!(!stored);
}
