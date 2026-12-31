//! Schema editing through the engine, then records written with `save`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use engine::Database;
use fmp12::File;
use fmp12::schema::{DataType, Indexing};
use fmp12::schema_edit::FieldSpec;

#[test]
fn new_file_new_table_records_saved() {
    let mut file = fmp12::File::from_bytes(fmp12::schema_edit::new_file("Notes").unwrap()).unwrap();
    let mut db = Database::load(&file).unwrap();
    let t = db.add_table(&mut file, "People").unwrap();
    let mut id = FieldSpec::new("Id", DataType::Number);
    id.auto_enter.serial = Some("1".into());
    let fid = db.add_field(&mut file, t, &id).unwrap();
    let name = db
        .add_field(&mut file, t, &FieldSpec::new("Name", DataType::Text))
        .unwrap();
    let label = db
        .add_field(
            &mut file,
            t,
            &FieldSpec::calculated("Label", DataType::Text, "Name & \" #\" & Id"),
        )
        .unwrap();
    // A record created before a later schema change survives it.
    let r = db.new_record(t).unwrap();
    db.tables.iter_mut().find(|x| x.id == t).unwrap().records[r]
        .values
        .insert(name, "Ada".into());
    db.add_field(&mut file, t, &FieldSpec::new("Born", DataType::Date))
        .unwrap();
    assert_eq!(db.value(t, r, label).to_text(), "Ada #1");
    let bytes = db.save(&file).unwrap();
    let file = fmp12::File::from_bytes(bytes).unwrap();
    let db = Database::load(&file).unwrap();
    let p = db.table(t).unwrap();
    assert_eq!(p.records.len(), 1);
    assert_eq!(p.records[0].values[&fid], "1");
    // Stored calculation written on save.
    assert_eq!(p.records[0].values[&label], "Ada #1");
}

/// One save that adds two records with a serial (indexed), changes a
/// global and stores a container: the later steps of the save read the
/// tables of the first one (`File::with_records`), and the file reopened
/// holds both serials and the next value after them.
#[test]
fn serials_global_and_container_in_one_save() {
    use fmp12::schema::Indexing;
    let mut file = fmp12::File::from_bytes(fmp12::schema_edit::new_file("Items").unwrap()).unwrap();
    let mut db = Database::load(&file).unwrap();
    let t = db.tables[0].id;
    let mut id = FieldSpec::new("Id", DataType::Number);
    id.auto_enter.serial = Some("1".into());
    id.storage.indexing = Indexing::All;
    let fid = db.add_field(&mut file, t, &id).unwrap();
    let mut g = FieldSpec::new("gNote", DataType::Text);
    g.storage.global = true;
    let gid = db.add_field(&mut file, t, &g).unwrap();
    let pic = db
        .add_field(&mut file, t, &FieldSpec::new("Pic", DataType::Container))
        .unwrap();
    let file = fmp12::File::from_bytes(db.save(&file).unwrap()).unwrap();
    let mut db = Database::load(&file).unwrap();

    let a = db.new_record(t).unwrap();
    let b = db.new_record(t).unwrap();
    db.set_values(t, a, &[(gid, "hello".into())]);
    db.insert_file(t, b, pic, 1, "a.txt", b"some bytes".to_vec());
    let file = fmp12::File::from_bytes(db.save(&file).unwrap()).unwrap();

    let db = Database::load(&file).unwrap();
    let ids: Vec<_> = (0..2).map(|r| db.value(t, r, fid).to_text()).collect();
    assert_eq!(ids, ["1", "2"]);
    assert_eq!(db.value(t, 0, gid).to_text(), "hello");
    assert_eq!(db.table(t).unwrap().containers.len(), 1);
    let ed = fmp12::schema_edit::Editor::open(&file).unwrap();
    assert_eq!(ed.next_serial(t, fid).as_deref(), Some("3"));
    let table = &fmp12::schema::tables(&file).unwrap()[0];
    assert_eq!(table.fields[&fid].serial_next, "3");
    assert_eq!(table.fields[&fid].indexing(), Indexing::All);
}

#[test]
fn rename_and_delete_through_the_engine() {
    let mut file = fmp12::File::from_bytes(fmp12::schema_edit::new_file("Notes").unwrap()).unwrap();
    let mut db = Database::load(&file).unwrap();
    let t = db.tables[0].id;
    let f = db
        .add_field(&mut file, t, &FieldSpec::new("Text", DataType::Text))
        .unwrap();
    let r = db.new_record(t).unwrap();
    db.tables[0].records[r].values.insert(f, "x".into());
    db.rename_table(&mut file, t, "Memos").unwrap();
    db.rename_field(&mut file, t, f, "Body").unwrap();
    assert_eq!(db.tables[0].name, "Memos");
    assert_eq!(db.tables[0].fields[0].name, "Body");
    assert_eq!(db.tables[0].records[0].values[&f], "x");
    db.delete_field(&mut file, t, f).unwrap();
    assert!(db.tables[0].records[0].values.is_empty());
    let t2 = db.add_table(&mut file, "Other").unwrap();
    db.delete_table(&mut file, t2, true).unwrap();
    assert_eq!(db.tables.len(), 1);
}

/// Clients (Id, Name, City) and Invoices (Id serial by 5, ClientId,
/// Amount, ClientName and ClientCity looked up), related by Clients::Id =
/// Invoices::ClientId, invoices sorted by amount (descending) and deleted
/// with their client; an occurrence "Big invoices" related by Id = ClientId
/// and Id < Amount. As in tools/oracle/graph_demo.sh, checked in FileMaker.
struct Shop {
    file: fmp12::File,
    db: Database,
    clients: u32,
    invoices: u32,
    cto: u32,
    f: std::collections::BTreeMap<&'static str, u32>,
}

fn shop() -> Shop {
    use fmp12::schema::{Lookup, NoMatch};
    use fmp12::schema_edit::{RelSide, RelationshipSpec};
    let mut file =
        fmp12::File::from_bytes(fmp12::schema_edit::new_file("Clients").unwrap()).unwrap();
    let mut db = Database::load(&file).unwrap();
    let c = db.tables[0].id;
    let mut f = std::collections::BTreeMap::new();
    for (n, t) in [
        ("Id", DataType::Number),
        ("Name", DataType::Text),
        ("City", DataType::Text),
    ] {
        f.insert(
            n,
            db.add_field(&mut file, c, &FieldSpec::new(n, t)).unwrap(),
        );
    }
    let i = db.add_table(&mut file, "Invoices").unwrap();
    let mut id = FieldSpec::new("Id", DataType::Number);
    id.auto_enter.serial = Some("1".into());
    id.auto_enter.serial_increment = 5;
    f.insert("InvoiceId", db.add_field(&mut file, i, &id).unwrap());
    for n in ["ClientId", "Amount"] {
        f.insert(
            n,
            db.add_field(&mut file, i, &FieldSpec::new(n, DataType::Number))
                .unwrap(),
        );
    }
    let to = |db: &Database, n: &str| db.occurrences.iter().find(|o| o.name == n).unwrap().id;
    let (cto, ito) = (to(&db, "Clients"), to(&db, "Invoices"));
    let mut rel = RelationshipSpec::equal(cto, f["Id"], ito, f["ClientId"]);
    rel.right_options = RelSide {
        create: true,
        delete: true,
        sort: vec![fmp12::graph::SortKey::new(
            ito,
            f["Amount"],
            fmp12::scripts::SortOrder::Descending,
        )],
    };
    db.add_relationship(&mut file, &rel).unwrap();
    let big = db.add_occurrence(&mut file, i, "Big invoices").unwrap();
    let mut rel = RelationshipSpec::equal(cto, f["Id"], big, f["ClientId"]);
    rel.predicates.push(fmp12::graph::Predicate {
        op: fmp12::graph::JoinOp::Less,
        left_field: f["Id"],
        right_field: f["Amount"],
    });
    db.add_relationship(&mut file, &rel).unwrap();
    for (n, src, no_match) in [
        ("ClientName", "Name", NoMatch::Constant("unknown".into())),
        ("ClientCity", "City", NoMatch::Lower),
    ] {
        let mut l = FieldSpec::new(n, DataType::Text);
        l.auto_enter.lookup = Some(Lookup {
            context: ito,
            from: cto,
            field: f[src],
            no_match,
            copy_empty: false,
        });
        f.insert(n, db.add_field(&mut file, i, &l).unwrap());
    }
    Shop {
        file,
        db,
        clients: c,
        invoices: i,
        cto,
        f,
    }
}

impl Shop {
    fn client(&mut self, id: &str, name: &str, city: &str) -> usize {
        let r = self.db.new_record(self.clients).unwrap();
        let v = [
            (self.f["Id"], id.to_string()),
            (self.f["Name"], name.into()),
            (self.f["City"], city.into()),
        ];
        self.db.set_values(self.clients, r, &v);
        r
    }
    fn invoice(&mut self, client: &str, amount: &str) -> usize {
        let r = self.db.new_record(self.invoices).unwrap();
        let v = [
            (self.f["ClientId"], client.to_string()),
            (self.f["Amount"], amount.into()),
        ];
        self.db.set_values(self.invoices, r, &v);
        r
    }
    fn get(&self, table: u32, r: usize, field: &str) -> String {
        self.db.value(table, r, self.f[field]).to_text()
    }
}

#[test]
fn related_records_through_new_relationships() {
    let mut s = shop();
    let ada = s.client("1", "Ada", "Paris");
    s.client("2", "Bob", "Lyon");
    for (c, a) in [("1", "5"), ("1", "20"), ("2", "1"), ("1", "1")] {
        s.invoice(c, a);
    }
    // Sorted by amount, descending; the second relationship also needs Id < Amount.
    let all = |src: &str| s.db.eval_source(src, s.clients, s.cto, Some(ada)).to_text();
    assert_eq!(all("List ( Invoices::Amount )"), "20\r5\r1");
    assert_eq!(all("Count ( Invoices::Amount )"), "3");
    assert_eq!(all("List ( ${Big invoices}::Amount )"), "5\r20");
    assert_eq!(all("Invoices::Amount"), "20");
    // Serial numbers step by 5.
    let ids: Vec<String> = (0..4).map(|r| s.get(s.invoices, r, "InvoiceId")).collect();
    assert_eq!(ids, ["1", "6", "11", "16"]);
}

#[test]
fn lookups_copy_when_the_match_field_changes() {
    let mut s = shop();
    s.client("1", "Ada", "Paris");
    s.client("2", "Bob", "Lyon");
    let r = s.invoice("2", "10");
    assert_eq!(s.get(s.invoices, r, "ClientName"), "Bob");
    assert_eq!(s.get(s.invoices, r, "ClientCity"), "Lyon");
    // No match: the constant, and the next lower match value's city.
    s.db.set_values(s.invoices, r, &[(s.f["ClientId"], "7".into())]);
    assert_eq!(s.get(s.invoices, r, "ClientName"), "unknown");
    assert_eq!(s.get(s.invoices, r, "ClientCity"), "Lyon");
    // Changing another field does not look up again.
    let i = s.db.tables.iter().position(|t| t.id == s.invoices).unwrap();
    s.db.tables[i].records[r]
        .values
        .insert(s.f["ClientName"], "kept".into());
    s.db.set_values(s.invoices, r, &[(s.f["Amount"], "3".into())]);
    assert_eq!(s.get(s.invoices, r, "ClientName"), "kept");
    s.db.set_values(s.invoices, r, &[(s.f["ClientId"], "1".into())]);
    assert_eq!(s.get(s.invoices, r, "ClientName"), "Ada");
    // Looked-up values are saved like typed ones.
    let file = fmp12::File::from_bytes(s.db.save(&s.file).unwrap()).unwrap();
    let db = Database::load(&file).unwrap();
    let t = db.table(s.invoices).unwrap();
    assert_eq!(t.records[0].values[&s.f["ClientName"]], "Ada");
}

#[test]
fn deleting_a_client_deletes_its_invoices() {
    let mut s = shop();
    let ada = s.client("1", "Ada", "Paris");
    s.client("2", "Bob", "Lyon");
    s.invoice("1", "5");
    s.invoice("2", "6");
    s.invoice("1", "7");
    let gone = s.db.delete_record(s.clients, ada);
    assert_eq!(gone.len(), 3);
    let inv = s.db.table(s.invoices).unwrap();
    assert_eq!(inv.records.len(), 1);
    assert_eq!(inv.records[0].values[&s.f["Amount"]], "6");
    // Deleting an invoice leaves its client (no delete option on the left).
    s.db.delete_record(s.invoices, 0);
    assert_eq!(s.db.table(s.clients).unwrap().records.len(), 1);
}

#[test]
fn value_lists_through_the_engine() {
    use fmp12::valuelists::Source;
    let mut s = shop();
    s.client("2", "Bob", "Lyon");
    let ada = s.client("1", "Ada", "Paris");
    s.invoice("1", "5");
    s.invoice("2", "6");
    s.invoice("1", "7");
    let ito =
        s.db.occurrences
            .iter()
            .find(|o| o.name == "Invoices")
            .unwrap()
            .id;
    let custom =
        s.db.add_value_list(&mut s.file, "Cities", &Source::Custom("Paris\rLyon".into()))
            .unwrap();
    let names = Source::Field {
        to: s.cto,
        field: s.f["Id"],
        second: Some((s.cto, s.f["Name"])),
        second_only: true,
        sort_by_second: true,
        related_from: None,
        resort: None,
    };
    let by_name = s.db.add_value_list(&mut s.file, "Ids", &names).unwrap();
    let related = Source::Field {
        to: ito,
        field: s.f["Amount"],
        second: None,
        second_only: false,
        sort_by_second: false,
        related_from: Some(s.cto),
        resort: None,
    };
    let amounts =
        s.db.add_value_list(&mut s.file, "Amounts", &related)
            .unwrap();
    assert_eq!(s.db.value_list_values(custom), ["Paris", "Lyon"]);
    // Ids sorted by the names they show (Ada 1, Bob 2).
    assert_eq!(s.db.value_list_values(by_name), ["1", "2"]);
    assert_eq!(
        s.db.value_list_values_from(amounts, Some((s.cto, ada))),
        ["5", "7"]
    );
    assert!(s.db.value_list_values_from(amounts, None).is_empty());
    s.db.delete_value_list(&mut s.file, custom).unwrap();
    assert_eq!(s.db.value_lists.len(), 2);
}

/// SCH-06 §2.3 « related values only »: ValueListItems, validation, a sort
/// and the second field's texts take the record's own related values.
#[test]
fn a_list_of_related_values_is_the_records_own() {
    use engine::Rule;
    use fmp12::valuelists::Source;
    let mut s = shop();
    let to = |s: &Shop, n: &str| s.db.occurrences.iter().find(|o| o.name == n).unwrap().id;
    let ito = to(&s, "Invoices");
    let related = |field, second| Source::Field {
        to: ito,
        field,
        second: Some((ito, second)).filter(|x| x.1 != 0),
        second_only: second != 0,
        sort_by_second: second != 0,
        related_from: Some(s.cto),
        resort: None,
    };
    let amounts = related(s.f["Amount"], 0);
    let named = related(s.f["Amount"], s.f["InvoiceId"]);
    let amounts =
        s.db.add_value_list(&mut s.file, "Amounts", &amounts)
            .unwrap();
    let named = s.db.add_value_list(&mut s.file, "Named", &named).unwrap();
    let mut best = FieldSpec::new("Best", DataType::Number);
    best.validation.value_list = Some(amounts);
    let of_client = s.db.add_field(&mut s.file, s.clients, &best).unwrap();
    let of_invoice = s.db.add_field(&mut s.file, s.invoices, &best).unwrap();
    // The list of a calculation that reads that very list.
    let all = FieldSpec::calculated("All", DataType::Text, "ValueListItems ( \"\" ; \"Loop\" )");
    let all = s.db.add_field(&mut s.file, s.invoices, &all).unwrap();
    s.db.add_value_list(&mut s.file, "Loop", &related(all, 0))
        .unwrap();
    let (ada, bob) = (s.client("1", "Ada", "Paris"), s.client("2", "Bob", "Lyon"));
    let (five, six) = (s.invoice("1", "5"), s.invoice("2", "6"));
    let seven = s.invoice("1", "7");

    let items = |s: &Shop, t, to, r| {
        let src = "ValueListItems ( \"\" ; \"Amounts\" )";
        s.db.eval_source(src, t, to, r).to_text()
    };
    assert_eq!(items(&s, s.clients, s.cto, Some(ada)), "5\r7");
    assert_eq!(items(&s, s.clients, s.cto, Some(bob)), "6");
    assert_eq!(items(&s, s.clients, s.cto, None), "");
    assert_eq!(
        items(&s, s.invoices, ito, Some(seven)),
        "5\r7",
        "its client's"
    );

    // Each record against its own list, an invoice against its client's.
    let mut refused = |t, r, f, v: &str| {
        s.db.set_values(t, r, &[(f, v.into())]);
        let bad = s.db.validate(t, r);
        bad.iter()
            .any(|e| (e.field, e.rule) == (f, Rule::ValueList))
    };
    let (c, i) = (s.clients, s.invoices);
    assert!(!refused(c, ada, of_client, "7") && refused(c, ada, of_client, "6"));
    assert!(!refused(c, bob, of_client, "6") && refused(c, bob, of_client, "7"));
    assert!(!refused(i, five, of_invoice, "7") && refused(i, five, of_invoice, "6"));

    let at = s.db.value_list_record(named, Some((s.cto, ada)));
    assert_eq!(at, Some((s.cto, ada)));
    assert_eq!(s.db.value_list_shown(named, at), ["5", "7"]);
    let labels = s.db.value_list_labels(named, at).unwrap();
    assert_eq!(labels.keys().collect::<Vec<_>>(), ["5", "7"]);

    // SCH-06 v1.4 R24: a sort ignores such a list: ascending, empty first.
    let blank = s.invoice("1", "");
    let by = fmp12::scripts::SortOrder::Custom(amounts);
    let by = [fmp12::graph::SortKey::new(ito, s.f["Amount"], by)];
    let mut found = vec![six, seven, blank, five];
    engine::sort_stored(&s.db, ito, &mut found, &by, false);
    assert_eq!(found, [blank, five, six, seven]);

    // The relationship gone, then the occurrences: nothing, and no crash.
    s.db.relationships.clear();
    assert_eq!(items(&s, s.clients, s.cto, Some(ada)), "");
    assert_eq!(items(&s, s.invoices, ito, Some(seven)), "");
    s.db.occurrences.clear();
    assert_eq!(s.db.value_list_record(amounts, Some((s.cto, ada))), None);
    assert!(
        s.db.value_list_shown(amounts, Some((s.cto, ada)))
            .is_empty()
    );
}

#[test]
fn saving_moves_the_next_serial_value() {
    let mut file = fmp12::File::from_bytes(fmp12::schema_edit::new_file("T").unwrap()).unwrap();
    let mut db = Database::load(&file).unwrap();
    let t = db.tables[0].id;
    let mut id = FieldSpec::new("Id", DataType::Number);
    id.auto_enter.serial = Some("1".into());
    let f = db.add_field(&mut file, t, &id).unwrap();
    db.new_record(t).unwrap();
    db.new_record(t).unwrap();
    let file = fmp12::File::from_bytes(db.save(&file).unwrap()).unwrap();
    let ed = fmp12::schema_edit::Editor::open(&file).unwrap();
    assert_eq!(ed.next_serial(t, f).as_deref(), Some("3"));
}

#[test]
fn relookup_copies_the_related_values_again() {
    let mut s = shop();
    let ada = s.client("1", "Ada", "Paris");
    let r = s.invoice("1", "10");
    let other = s.invoice("1", "20");
    // The client's name changes: looked-up values keep the old one…
    let c = s.db.tables.iter().position(|t| t.id == s.clients).unwrap();
    s.db.tables[c].records[ada]
        .values
        .insert(s.f["Name"], "Ada L.".into());
    assert_eq!(s.get(s.invoices, r, "ClientName"), "Ada");
    // …until Relookup Field Contents on the match field.
    s.db.relookup(s.invoices, &[r], s.f["ClientId"]);
    assert_eq!(s.get(s.invoices, r, "ClientName"), "Ada L.");
    assert_eq!(s.get(s.invoices, other, "ClientName"), "Ada");
    // A field no lookup matches on changes nothing.
    s.db.relookup(s.invoices, &[other], s.f["Amount"]);
    assert_eq!(s.get(s.invoices, other, "ClientName"), "Ada");
}

#[test]
fn value_list_size_and_custom_message_validation() {
    use engine::Rule;
    use fmp12::valuelists::Source;
    let mut s = shop();
    let sizes =
        s.db.add_value_list(&mut s.file, "Sizes", &Source::Custom("S\rM\rL".into()))
            .unwrap();
    let mut size = FieldSpec::new("Size", DataType::Text);
    size.validation.value_list = Some(sizes);
    let size = s.db.add_field(&mut s.file, s.invoices, &size).unwrap();
    let mut code = FieldSpec::new("Code", DataType::Text);
    code.validation.max_chars = Some(3);
    code.validation.message = Some("\"At most \" & 3 & \" characters\"".into());
    let code = s.db.add_field(&mut s.file, s.invoices, &code).unwrap();
    let r = s.invoice("1", "5");
    let rules = |s: &Shop| -> Vec<(u32, Rule, u32)> {
        s.db.validate(s.invoices, r)
            .iter()
            .map(|e| (e.field, e.rule, e.rule.code()))
            .collect()
    };
    assert!(rules(&s).is_empty());
    s.db.set_values(s.invoices, r, &[(size, "XL".into()), (code, "ABCD".into())]);
    assert_eq!(
        rules(&s),
        [(size, Rule::ValueList, 506), (code, Rule::MaxChars, 511)]
    );
    // Value list values match whatever the case; the message is a calculation.
    s.db.set_values(s.invoices, r, &[(size, "m".into()), (code, "ABC".into())]);
    assert!(rules(&s).is_empty());
    assert_eq!(s.db.validation_message(s.invoices, r, size), None);
    assert_eq!(
        s.db.validation_message(s.invoices, r, code).as_deref(),
        Some("At most 3 characters")
    );
}

/// "In range" (503) and "validated by calculation" (507, `Self` is the
/// value), checked in the dialog's order (range before calculation before
/// maximum characters) on data entry; "always" reported for imports and
/// skipped commits. The script commit part follows FileMaker 26
/// (tools/oracle/validation_check.ps1).
#[test]
fn range_and_calculation_validation() {
    use engine::Rule;
    let mut s = shop();
    let mut qty = FieldSpec::new("Qty", DataType::Number);
    qty.validation.range = Some(("1".into(), "10".into()));
    qty.validation.calculation = Some("Mod ( Self ; 2 ) = 0".into());
    qty.validation.max_chars = Some(1);
    qty.validation.always = true;
    qty.validation.allow_override = false;
    let qty = s.db.add_field(&mut s.file, s.invoices, &qty).unwrap();
    let mut day = FieldSpec::new("Day", DataType::Date);
    day.validation.range = Some(("1/1/2020".into(), "31/12/2020".into()));
    let day = s.db.add_field(&mut s.file, s.invoices, &day).unwrap();
    let mut note = FieldSpec::new("Note", DataType::Text);
    note.validation.calculation = Some("Length ( Self ) > 2 or Amount < 100".into());
    let note = s.db.add_field(&mut s.file, s.invoices, &note).unwrap();
    let r = s.invoice("1", "5");
    let rules = |s: &Shop| -> Vec<(u32, Rule, u32)> {
        s.db.validate(s.invoices, r)
            .iter()
            .map(|e| (e.field, e.rule, e.rule.code()))
            .collect()
    };
    assert!(rules(&s).is_empty());
    let set = |s: &mut Shop, f: u32, v: &str| s.db.set_values(s.invoices, r, &[(f, v.into())]);
    set(&mut s, qty, "12");
    assert_eq!(rules(&s), [(qty, Rule::Range, 503)]);
    set(&mut s, qty, "3");
    assert_eq!(rules(&s), [(qty, Rule::Calculation, 507)]);
    set(&mut s, qty, "4");
    assert!(rules(&s).is_empty());
    set(&mut s, qty, "10");
    assert_eq!(rules(&s), [(qty, Rule::MaxChars, 511)]);
    let e = s.db.validate(s.invoices, r)[0];
    assert!(e.always && !e.can_override);
    set(&mut s, qty, "");
    set(&mut s, day, "15/6/2021");
    assert_eq!(rules(&s), [(day, Rule::Range, 503)]);
    set(&mut s, day, "15/6/2020");
    assert!(rules(&s).is_empty());
    // A calculation does not run on an empty value.
    let amount = s.f["Amount"];
    set(&mut s, amount, "500");
    assert!(rules(&s).is_empty());
    set(&mut s, note, "x");
    assert_eq!(rules(&s), [(note, Rule::Calculation, 507)]);
    set(&mut s, note, "big order");
    set(&mut s, amount, "50");
    assert!(rules(&s).is_empty());
    // A script's commit (FileMaker 26, Set Field then Commit Records):
    // ranges and maximum characters are not checked, calculations are,
    // and the first failing field by id is reported.
    let script = |s: &Shop| -> Vec<u32> {
        s.db.validate_script(s.invoices, r)
            .iter()
            .map(|e| e.rule.code())
            .collect()
    };
    set(&mut s, qty, "12");
    assert!(script(&s).is_empty());
    set(&mut s, qty, "13");
    assert_eq!(script(&s), [507]);
    set(&mut s, day, "15/6/2021");
    set(&mut s, note, "x");
    set(&mut s, amount, "500");
    assert_eq!(script(&s), [507, 507]);
}

/// Auto-enter calculations see `Self` and evaluate again when a field
/// they use changes: over the value when "Do not replace existing value"
/// is off, only into an empty field when it is on.
#[test]
fn auto_enter_self_and_reevaluation() {
    let mut s = shop();
    let mut total = FieldSpec::new("WithTax", DataType::Number);
    total.auto_enter.calculation = Some("Amount * 2".into());
    total.auto_enter.replace_existing = true;
    let total = s.db.add_field(&mut s.file, s.invoices, &total).unwrap();
    let mut first = FieldSpec::new("FirstAmount", DataType::Number);
    first.auto_enter.calculation = Some("If ( IsEmpty ( Self ) ; Amount ; Self )".into());
    let first = s.db.add_field(&mut s.file, s.invoices, &first).unwrap();
    let r = s.invoice("1", "5");
    let get = |s: &Shop, f: u32| s.db.value(s.invoices, r, f).to_text();
    assert_eq!(get(&s, total), "10");
    assert_eq!(get(&s, first), "5");
    let amount = s.f["Amount"];
    s.db.set_values(s.invoices, r, &[(amount, "7".into())]);
    assert_eq!(get(&s, total), "14");
    assert_eq!(get(&s, first), "5");
}

#[test]
fn summary_options_written_and_computed() {
    use fmp12::schema::SummaryOp;
    use fmp12::schema_edit::FieldType;
    let mut s = shop();
    for (c, a) in [("1", "10"), ("1", "5"), ("2", "30")] {
        s.invoice(c, a);
    }
    let amount = s.f["Amount"];
    let summary = |name: &str, op, running| FieldSpec {
        field_type: FieldType::Summary {
            op,
            field: amount,
            running,
            by: None,
        },
        ..FieldSpec::new(name, DataType::Number)
    };
    let pop = summary("Pop", SummaryOp::StandardDeviation, true);
    let pop = s.db.add_field(&mut s.file, s.invoices, &pop).unwrap();
    let list = summary("List", SummaryOp::List, false);
    let list = s.db.add_field(&mut s.file, s.invoices, &list).unwrap();
    let running = summary("Running", SummaryOp::Total, true);
    let running = s.db.add_field(&mut s.file, s.invoices, &running).unwrap();
    let t = s.db.table(s.invoices).unwrap();
    assert!(t.field(pop).unwrap().def.summary_population());
    let op = t.field(list).unwrap().def.summary().unwrap().op;
    assert_eq!(op, SummaryOp::List);
    // Population standard deviation of 10, 5, 30: sqrt(350 / 3).
    let v = s.db.value(s.invoices, 0, pop).to_text();
    assert!(v.starts_with("10.801234497"), "{v}");
    assert_eq!(s.db.value(s.invoices, 0, list).to_text(), "10\r5\r30");
    // A running total in table order (the engine has no found set).
    let run: Vec<String> = (0..3)
        .map(|r| s.db.value(s.invoices, r, running).to_text())
        .collect();
    assert_eq!(run, ["10", "15", "45"]);
    // The options survive a save and a reload.
    let file = fmp12::File::from_bytes(s.db.save(&s.file).unwrap()).unwrap();
    let db = Database::load(&file).unwrap();
    let t = db.table(s.invoices).unwrap();
    assert!(t.field(pop).unwrap().def.summary_population());
}

/// File › Import Records from another `.fmp12`: its tables as rows, then
/// imported by field name.
#[test]
fn import_from_fmp12_file() {
    let mut file = fmp12::File::from_bytes(fmp12::schema_edit::new_file("Notes").unwrap()).unwrap();
    let mut db = Database::load(&file).unwrap();
    let t = db.add_table(&mut file, "People").unwrap();
    let name = db
        .add_field(&mut file, t, &FieldSpec::new("Name", DataType::Text))
        .unwrap();
    let born = db
        .add_field(&mut file, t, &FieldSpec::new("Born", DataType::Date))
        .unwrap();
    for (n, b) in [("Ada", "12/10/1815"), ("Bob", "")] {
        let r = db.new_record(t).unwrap();
        db.set_values(t, r, &[(name, n.into()), (born, b.into())]);
    }
    let bytes = db.save(&file).unwrap();
    let tables = engine::import::fmp12_source(&bytes, &db.locale).unwrap();
    let rows = &tables.iter().find(|t| t.name == "People").unwrap().rows;
    assert_eq!(rows[0], ["Name", "Born"]);
    assert_eq!(rows[1], ["Ada", "12/10/1815"]);
    // Into a copy without records.
    let mut dst = Database::load(&fmp12::File::from_bytes(bytes).unwrap()).unwrap();
    dst.tables
        .iter_mut()
        .find(|x| x.id == t)
        .unwrap()
        .records
        .clear();
    let o = engine::import::Options {
        format: engine::export::Format::Tab,
        first_row_names: true,
        mapping: engine::import::Mapping::ByName,
        mode: engine::import::Mode::Add,
        auto_enter: true,
        ..Default::default()
    };
    let rep = engine::import::import(&mut dst, t, &[], rows.clone(), &o).unwrap();
    assert_eq!(rep.added.len(), 2);
    assert_eq!(dst.value(t, 1, name).to_text(), "Bob");
}

/// CAL-03: a stored calculation keeps its result in the record. A field
/// edit recomputes it (and the calculation reading it), the save writes
/// the new results, and the file reopened reads them without evaluating;
/// a failed formula stores `?` (CAL-04 §2.5); a changed formula is
/// evaluated again in every record.
#[test]
fn stored_calculation_follows_an_edit_through_save() {
    let mut file = fmp12::File::from_bytes(fmp12::schema_edit::new_file("Notes").unwrap()).unwrap();
    let mut db = Database::load(&file).unwrap();
    let t = db.tables[0].id;
    let name = db
        .add_field(&mut file, t, &FieldSpec::new("Name", DataType::Text))
        .unwrap();
    let up = FieldSpec::calculated("Up", DataType::Text, "Upper ( Name )");
    let up = db.add_field(&mut file, t, &up).unwrap();
    let bang = FieldSpec::calculated("Bang", DataType::Text, "Up & \"!\"");
    let bang = db.add_field(&mut file, t, &bang).unwrap();
    let err = FieldSpec::calculated("Err", DataType::Number, "Length ( Name ) / 0");
    let err = db.add_field(&mut file, t, &err).unwrap();
    let r = db.new_record(t).unwrap();
    db.set_values(t, r, &[(name, "ada".into())]);
    assert_eq!(db.tables[0].records[r].values[&up], "ADA");
    assert_eq!(db.value(t, r, bang).to_text(), "ADA!");
    assert_eq!(db.tables[0].records[r].values[&err], "?");
    let file = fmp12::File::from_bytes(db.save(&file).unwrap()).unwrap();
    let mut db = Database::load(&file).unwrap();
    assert_eq!(db.value(t, 0, bang).to_text(), "ADA!");
    assert_eq!(db.value(t, 0, err).to_text(), "?");
    // Read from the record, not evaluated: what the record holds shows.
    db.tables[0].records[0].values.insert(up, "KEPT".into());
    assert_eq!(db.value(t, 0, up).to_text(), "KEPT");
    db.set_values(t, 0, &[(name, "bob".into())]);
    assert_eq!(db.value(t, 0, up).to_text(), "BOB");
    let mut file = fmp12::File::from_bytes(db.save(&file).unwrap()).unwrap();
    let mut db = Database::load(&file).unwrap();
    let p = &db.tables[0].records[0].values;
    assert_eq!((p[&up].as_str(), p[&bang].as_str()), ("BOB", "BOB!"));
    // The formula changed in Manage Database: every record follows.
    let lower = FieldSpec::calculated("Up", DataType::Text, "Lower ( Name )");
    db.set_field(&mut file, t, up, &lower).unwrap();
    assert_eq!(db.tables[0].records[0].values[&up], "bob");
    assert_eq!(db.value(t, 0, bang).to_text(), "bob!");
}

/// SCH-04 v1.7 §2.9, U05 / U06: a file whose field-use tree `03/11/01/0E`
/// is missing, or only its table's node, opens and recalculates: BaseCraft
/// computes dependencies from the formulas. A node that is present but
/// wrong (U08's case) is not read either.
#[test]
fn missing_field_use_tree_opens_and_recalculates() {
    use fmp12::write::{Entry, Item};
    let mut file = fmp12::File::from_bytes(fmp12::schema_edit::new_file("Notes").unwrap()).unwrap();
    let mut db = Database::load(&file).unwrap();
    let t = db.tables[0].id;
    let name = db
        .add_field(&mut file, t, &FieldSpec::new("Name", DataType::Text))
        .unwrap();
    let up = FieldSpec::calculated("Up", DataType::Text, "Upper ( Name )");
    let up = db.add_field(&mut file, t, &up).unwrap();
    let bang = FieldSpec::calculated("Bang", DataType::Text, "Up & \"!\"");
    let bang = db.add_field(&mut file, t, &bang).unwrap();
    let r = db.new_record(t).unwrap();
    db.set_values(t, r, &[(name, "ada".into())]);
    let saved = fmp12::File::from_bytes(db.save(&file).unwrap()).unwrap();
    // A wrong node for the table, as a stale writer would leave it.
    let uses: Vec<Vec<u8>> = vec![vec![3], vec![0x11], vec![1], vec![0x0E]];
    let node = [
        uses.clone(),
        vec![(t as u16 - 128 + 0x8000).to_be_bytes().to_vec()],
    ]
    .concat();
    let mut es = fmp12::write::entries(&saved).unwrap();
    for p in [node.clone(), [node.clone(), vec![vec![0xFF]]].concat()] {
        if !es.iter().any(|e| e.path == p && e.item == [0x80]) {
            es.push(Entry {
                path: p,
                item: vec![0x80],
            });
        }
    }
    es.push(Entry {
        path: [node.clone(), vec![vec![0xFF]]].concat(),
        item: fmp12::write::encode(&Item::Kv {
            key: bang,
            data: vec![1, 9],
        }),
    });
    let copy = |drop: &[Vec<u8>]| {
        let mut es = es.clone();
        es.retain(|e| drop.is_empty() || !e.path.starts_with(drop));
        fmp12::write::sort(&mut es);
        fmp12::File::from_bytes(fmp12::write::build(&saved.bytes()[..fmp12::SECTOR], &es).unwrap())
            .unwrap()
    };
    // M0: the whole tree; M1: the table's node; M2: the wrong node kept.
    for (case, drop) in [("M0", &uses[..]), ("M1", &node[..]), ("M2", &[][..])] {
        let file = copy(drop);
        let has = fmp12::write::entries(&file)
            .unwrap()
            .iter()
            .any(|e| e.path.starts_with(&node));
        assert_eq!(has, case == "M2", "{case}");
        let mut db = Database::load(&file).unwrap();
        assert_eq!(db.value(t, 0, bang).to_text(), "ADA!", "{case}");
        db.set_values(t, 0, &[(name, "bob".into())]);
        assert_eq!(db.value(t, 0, bang).to_text(), "BOB!", "{case}");
        let db =
            Database::load(&fmp12::File::from_bytes(db.save(&file).unwrap()).unwrap()).unwrap();
        let v = &db.tables[0].records[0].values;
        assert_eq!(
            (v[&up].as_str(), v[&bang].as_str()),
            ("BOB", "BOB!"),
            "{case}"
        );
    }
}

/// Auto-enter « Data »: a new record gets the value; a duplicate keeps the
/// copied one, even when it was emptied.
#[test]
fn auto_enter_data_fills_new_records() {
    let bytes = fmp12::schema_edit::new_file("Data").unwrap();
    let mut file = fmp12::File::from_bytes(bytes).unwrap();
    let mut db = Database::load(&file).unwrap();
    let t = db.tables[0].id;
    let mut spec = FieldSpec::new("Status", DataType::Text);
    spec.auto_enter.constant = Some("Open".into());
    let f = db.add_field(&mut file, t, &spec).unwrap();
    let file = fmp12::File::from_bytes(db.save(&file).unwrap()).unwrap();
    let mut db = Database::load(&file).unwrap();
    let r = db.new_record(t).unwrap();
    assert_eq!(db.value(t, r, f).to_text(), "Open");
    db.set_values(t, r, &[(f, String::new())]);
    let copy = db.duplicate_record(t, r).unwrap();
    assert!(db.value(t, copy, f).is_empty());
}

/// Renaming a field a stored calculation names changes no formula: the
/// results stored in the records stay (CAL-03 §2.1: evaluated again for
/// every record when the field is defined or its formula changes). Seen
/// with `Random`, whose result a new evaluation changes.
#[test]
fn renaming_a_field_keeps_the_stored_results_of_calculations_naming_it() {
    let mut file = fmp12::File::from_bytes(fmp12::schema_edit::new_file("Notes").unwrap()).unwrap();
    let mut db = Database::load(&file).unwrap();
    let t = db.tables[0].id;
    let name = db
        .add_field(&mut file, t, &FieldSpec::new("Nom", DataType::Text))
        .unwrap();
    let draw = FieldSpec::calculated("Draw", DataType::Text, "Nom & Random");
    let draw = db.add_field(&mut file, t, &draw).unwrap();
    for n in ["ada", "bob"] {
        let r = db.new_record(t).unwrap();
        db.set_values(t, r, &[(name, n.into())]);
    }
    let mut file = fmp12::File::from_bytes(db.save(&file).unwrap()).unwrap();
    let mut db = Database::load(&file).unwrap();
    let stored = |db: &Database| -> Vec<String> {
        let all = db.tables[0].records.iter();
        all.map(|r| r.values[&draw].clone()).collect()
    };
    let before = stored(&db);
    assert!(
        before[0].len() > 4 && before[0].starts_with("ada"),
        "{before:?}"
    );
    // Another change of the schema leaves them.
    db.add_field(&mut file, t, &FieldSpec::new("Other", DataType::Text))
        .unwrap();
    assert_eq!(stored(&db), before, "after a field was added");
    db.rename_field(&mut file, t, name, "Nom de famille")
        .unwrap();
    assert_eq!(stored(&db), before, "after Nom was renamed");
}

/// `GetFieldName ( field )` gives `occurrence::field` (CAL-21 §2.2), for
/// a field of the calculation's own occurrence written without it too.
#[test]
fn get_field_name_of_an_unqualified_field_names_its_occurrence() {
    let mut file = fmp12::File::from_bytes(fmp12::schema_edit::new_file("Notes").unwrap()).unwrap();
    let mut db = Database::load(&file).unwrap();
    let (t, to) = (db.tables[0].id, db.occurrences[0].id);
    assert_eq!(db.occurrences[0].name, "Notes");
    db.add_field(&mut file, t, &FieldSpec::new("Name", DataType::Text))
        .unwrap();
    let who = FieldSpec::calculated("Who", DataType::Text, "GetFieldName ( Name )");
    let who = db.add_field(&mut file, t, &who).unwrap();
    let r = db.new_record(t).unwrap();
    let typed = |s: &str| db.eval_source(s, t, to, Some(r)).to_text();
    let got = [
        typed("GetFieldName ( Notes::Name )"),
        typed("GetFieldName ( Name )"),
        typed("GetFieldName ( Evaluate ( \"Name\" ) )"),
        db.value(t, r, who).to_text(),
    ];
    assert_eq!(got, ["Notes::Name"; 4]);
}

/// CAL-03 §2.2, GLB-D1 R12: a calculation made unstored because its field
/// became global keeps no value in the records, and no index; a stored one
/// and the other fields keep theirs. The change is signed (SCH-01 §2.4).
#[test]
fn a_calculation_made_unstored_leaves_the_records() {
    let mut file = File::from_bytes(fmp12::schema_edit::new_file("T").unwrap()).unwrap();
    let mut db = Database::load(&file).unwrap();
    let t = db.tables[0].id;
    let mut add = |s: &FieldSpec| db.add_field(&mut file, t, s).unwrap();
    let a = add(&FieldSpec::new("a", DataType::Number));
    let b = add(&FieldSpec::new("b", DataType::Number));
    let mut calcs = [("ca", "a * 2"), ("cb", "b * 3")]
        .map(|(n, c)| FieldSpec::calculated(n, DataType::Number, c));
    calcs[0].storage.indexing = Indexing::All;
    let [ca, cb] = calcs.map(|s| add(&s));
    for n in ["5", "7"] {
        let r = db.new_record(t).unwrap();
        db.set_values(t, r, &[(a, n.into()), (b, n.into())]);
    }
    file = File::from_bytes(db.save(&file).unwrap()).unwrap();
    let held = |f: &File| {
        let s = fmp12::schema::tables(f).unwrap().remove(0);
        fmp12::schema::records(f, &s).unwrap()
    };
    assert_eq!(held(&file)[&1][&ca], "10");
    let mut s = db.editor(&file).unwrap().field_spec(t, a).unwrap();
    s.storage.global = true;
    db.set_field(&mut file, t, a, &s).unwrap();
    let out = File::from_bytes(db.save(&file).unwrap()).unwrap();
    for r in held(&out).values() {
        assert!(!r.contains_key(&ca), "{r:?}");
        assert!(r.contains_key(&b) && r.contains_key(&cb), "{r:?}");
    }
    let x = fmstore::fields::read_fields(out.bytes(), t).unwrap();
    let meta = &x.fields[&ca].meta;
    assert_eq!(meta.account.as_deref(), Some("Admin"));
    assert_eq!(meta.user, Some(calc::functions::user_name()));
}

/// Clients and their invoices of amounts empty, 5 and 7, through an
/// occurrence `Bills` in creation order; a second client has none.
fn billed() -> (Shop, usize, usize) {
    use fmp12::schema_edit::RelationshipSpec;
    let mut s = shop();
    let bills =
        s.db.add_occurrence(&mut s.file, s.invoices, "Bills")
            .unwrap();
    let rel = RelationshipSpec::equal(s.cto, s.f["Id"], bills, s.f["ClientId"]);
    s.db.add_relationship(&mut s.file, &rel).unwrap();
    let ada = s.db.new_record(s.clients).unwrap();
    let bob = s.db.new_record(s.clients).unwrap();
    let id = s.f["Id"];
    s.db.set_values(s.clients, ada, &[(id, "1".into())]);
    s.db.set_values(s.clients, bob, &[(id, "2".into())]);
    for amount in ["", "5", "7"] {
        s.invoice("1", amount);
    }
    (s, ada, bob)
}

/// "Do not evaluate if all referenced fields are empty": a formula that
/// reads several values of a field is evaluated when one of them is not
/// empty, even if the first is (CAL-D1 R3).
#[test]
fn a_calculation_is_skipped_when_every_value_it_reads_is_empty() {
    let (mut s, ada, bob) = billed();
    for (formula, with, without) in [
        ("Sum ( Bills::Amount )", "12", ""),
        ("Count ( Bills::Amount )", "2", ""),
        ("GetNthRecord ( Bills::Amount ; 2 )", "5", ""),
        ("Last ( Bills::Amount ) & \"x\"", "7x", ""),
        ("Bills::Amount & \"x\"", "", ""),
        ("Sum ( Bills::Amount ) + Id", "13", "2"),
    ] {
        let mut f = FieldSpec::calculated("Calc", DataType::Text, formula);
        if let fmp12::schema_edit::FieldType::Calculated {
            stored, skip_empty, ..
        } = &mut f.field_type
        {
            (*stored, *skip_empty) = (false, true);
        }
        let id = s.db.add_field(&mut s.file, s.clients, &f).unwrap();
        let read = |r| s.db.value(s.clients, r, id).to_text();
        assert_eq!(
            (read(ada), read(bob)),
            (with.into(), without.into()),
            "{formula}"
        );
        s.db.delete_field(&mut s.file, s.clients, id).unwrap();
    }
}

/// A validation calculation and its message are evaluated from their own
/// occurrence, also in a field that has no other formula.
#[test]
fn a_validation_reads_related_fields() {
    let mut s = shop();
    let r = s.db.new_record(s.clients).unwrap();
    s.db.set_values(s.clients, r, &[(s.f["Id"], "1".into())]);
    let mut limit = FieldSpec::new("Limit", DataType::Number);
    limit.validation.always = true;
    let limit = s.db.add_field(&mut s.file, s.clients, &limit).unwrap();
    s.db.set_values(s.clients, r, &[(limit, "10".into())]);
    let mut qty = FieldSpec::new("Qty", DataType::Number);
    qty.validation.calculation = Some("Self ≤ Clients::Limit".into());
    qty.validation.message = Some("\"At most \" & Clients::Limit".into());
    let qty = s.db.add_field(&mut s.file, s.invoices, &qty).unwrap();
    let i = s.invoice("1", "5");
    for (v, wrong) in [("3", false), ("30", true)] {
        s.db.set_values(s.invoices, i, &[(qty, v.into())]);
        let errors = s.db.validate(s.invoices, i);
        assert_eq!(errors.iter().any(|e| e.field == qty), wrong, "{v}");
    }
    let message = s.db.validation_message(s.invoices, i, qty);
    assert_eq!(message.as_deref(), Some("At most 10"));
}

/// CAL-D4 R1, R12: a stored related field with no related record is not
/// valid, and no error.
#[test]
fn a_field_without_related_record_is_not_valid() {
    let (mut s, ada, bob) = billed();
    let mut g = FieldSpec::new("Rate", DataType::Text);
    g.storage.global = true;
    s.db.add_field(&mut s.file, s.invoices, &g).unwrap();
    let eval = |r, src: &str| s.db.eval_source(src, s.clients, s.cto, Some(r)).to_text();
    for (src, with, without) in [
        ("IsValid ( Bills::Amount )", "1", "0"),
        ("IsValid ( Bills::Amount & \"x\" )", "1", "0"),
        ("IsValid ( Bills::Rate )", "1", "1"),
        ("EvaluationError ( Bills::Amount )", "0", "0"),
        ("EvaluationError ( Bills::Amount & 1/0 )", "15", "15"),
        ("IsValid ( Name )", "1", "1"),
        (
            "IsValid ( If ( IsValid ( Bills::Amount ) ; 1 ; 2 ) )",
            "1",
            "1",
        ),
    ] {
        assert_eq!(
            (eval(ada, src), eval(bob, src)),
            (with.into(), without.into()),
            "{src}"
        );
    }
}

/// CAL-D4 R17: a calculation in error is left out of the totals.
#[test]
fn a_failed_line_does_not_spoil_a_total() {
    let (mut s, ada, _) = billed();
    for (name, ty) in [("Unit", DataType::Number), ("Label", DataType::Text)] {
        let f = FieldSpec::calculated(name, ty, "70 / Amount");
        s.db.add_field(&mut s.file, s.invoices, &f).unwrap();
    }
    let extra = s.invoice("1", "0");
    let eval = |r, src: &str| s.db.eval_source(src, s.clients, s.cto, Some(r)).to_text();
    for (src, want) in [
        ("Bills::Amount & Sum ( Bills::Unit )", "24"),
        ("Average ( Bills::Unit )", "12"),
        ("Min ( Bills::Unit )", "10"),
        ("Max ( Bills::Unit )", "14"),
        ("Count ( Bills::Unit )", "2"),
        ("Sum ( Bills::Label )", "24"),
        ("Count ( Bills::Label )", "4"),
        ("List ( Bills::Unit )", "?\r14\r10\r?"),
        ("StDevP ( Bills::Unit )", "2"),
    ] {
        assert_eq!(eval(ada, src), want, "{src}");
    }
    let own = |src: &str| {
        let to =
            s.db.occurrences
                .iter()
                .find(|o| o.name == "Invoices")
                .unwrap()
                .id;
        s.db.eval_source(src, s.invoices, to, Some(extra)).to_text()
    };
    assert_eq!(own("Sum ( Unit )"), "");
    assert_eq!(own("Sum ( Unit ; 2 )"), "2");
}

/// CAL-D7 R20, V34, V80, V135.
#[test]
fn sql_reads_the_record_id_and_its_modifications() {
    let (mut s, _, _) = billed();
    let get = |s: &Shop, src: &str| s.db.eval_source(src, s.clients, s.cto, Some(0)).to_text();
    let sql = |s: &Shop, q: &str| get(s, &format!("ExecuteSQL ( \"{q}\" ; \",\" ; \"\" )"));
    let own = get(
        &s,
        "Get ( RecordID ) & \",\" & Get ( RecordModificationCount )",
    );
    let q = "SELECT ROWID, rowmodid FROM Clients WHERE Id = 1";
    assert_eq!(sql(&s, q), own);
    let q = "SELECT c.ROWID FROM Clients c, Bills b WHERE b.Amount = 5 AND c.Id = 1";
    assert_eq!(sql(&s, q), own.split_once(',').unwrap().0);
    let several = "SELECT ROWID FROM Clients c, Bills b";
    assert_eq!(sql(&s, several), "?");
    // Not in `*`, and a field of that name is read first.
    assert_eq!(sql(&s, "SELECT * FROM Clients WHERE Id = 1"), "1,,");
    let f = FieldSpec::new("ROWMODID", DataType::Text);
    let f = s.db.add_field(&mut s.file, s.clients, &f).unwrap();
    s.db.set_values(s.clients, 0, &[(f, "mine".into())]);
    assert_eq!(sql(&s, "SELECT ROWMODID FROM Clients WHERE Id = 1"), "mine");
}
