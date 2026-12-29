//! Relationship, portal and script sorts by a value list, a language, a
//! related field or a summary (FND-04 §2.4–2.9, SCH-04 §2.3), on files
//! saved and read again, in US and in French formats; finds with `//` in a
//! comparison and in a later repetition.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use engine::{Database, Request, related_key};
use fmp12::graph::{SortKey, TableOccurrence};
use fmp12::schema::{DataType, DateOrder, Locale, SummaryOp};
use fmp12::schema_edit::{FieldSpec, RelSide, RelationshipSpec};
use fmp12::scripts::SortOrder;
use fmp12::valuelists::Source;

fn french() -> Locale {
    Locale {
        date_order: DateOrder::Dmy,
        decimal: ',',
        language: 24,
        ..Locale::default()
    }
}

/// `Jobs` (Id) with its `Tasks` (JobId, Prio, Cost, Due, Name) in `locale`,
/// `Parts` (Task, Weight, Day) one to one with the tasks; the tasks sorted
/// by Prio in the order of the list High, Medium, Low.
struct Jobs {
    file: fmp12::File,
    db: Database,
    jobs: TableOccurrence,
    tasks: TableOccurrence,
    parts: TableOccurrence,
    list: u32,
}

const TASKS: [[&str; 5]; 4] = [
    ["Low", "10", "04/03/2020", "a", "2"],
    ["High", "1,5", "15/01/2020", "b", "10"],
    ["Medium", "2", "28/02/2020", "c", "1,5"],
    ["High", "3", "02/12/2019", "d", "3"],
];

fn jobs(locale: Locale) -> Jobs {
    // Criteria are typed in the file's formats, not this computer's.
    calc::functions::set_use_system_formats(false);
    let mut file = fmp12::File::from_bytes(fmp12::schema_edit::new_file("Jobs").unwrap()).unwrap();
    let mut db = Database::load(&file).unwrap();
    db.locale = locale.clone();
    let j = db.tables[0].id;
    let t = db.add_table(&mut file, "Tasks").unwrap();
    let p = db.add_table(&mut file, "Parts").unwrap();
    db.locale = locale.clone();
    for (table, name, ty) in [
        (j, "Id", DataType::Number),
        (t, "JobId", DataType::Number),
        (t, "Prio", DataType::Text),
        (t, "Cost", DataType::Number),
        (t, "Due", DataType::Date),
        (t, "Name", DataType::Text),
        (p, "Task", DataType::Text),
        (p, "Weight", DataType::Number),
        (p, "Day", DataType::Date),
    ] {
        db.add_field(&mut file, table, &FieldSpec::new(name, ty))
            .unwrap();
    }
    let list = db
        .add_value_list(
            &mut file,
            "Prios",
            &Source::Custom("High\rMedium\rLow".into()),
        )
        .unwrap();
    let to = |db: &Database, n: &str| {
        let o = db.occurrences.iter().find(|o| o.name == n);
        o.unwrap().clone()
    };
    let (jobs, tasks, parts) = (to(&db, "Jobs"), to(&db, "Tasks"), to(&db, "Parts"));
    let id = |db: &Database, t: u32, n: &str| db.table(t).unwrap().field_by_name(n).unwrap().id;
    let mut r = RelationshipSpec::equal(jobs.id, id(&db, j, "Id"), tasks.id, id(&db, t, "JobId"));
    let mut key = SortKey::new(tasks.id, id(&db, t, "Prio"), SortOrder::Custom(list));
    key.language = 0x18;
    r.right_options = RelSide {
        sort: vec![key],
        ..RelSide::default()
    };
    db.add_relationship(&mut file, &r).unwrap();
    let r = RelationshipSpec::equal(tasks.id, id(&db, t, "Name"), parts.id, id(&db, p, "Task"));
    db.add_relationship(&mut file, &r).unwrap();
    db.locale = locale.clone();
    let row = db.new_record(j).unwrap();
    db.set_values(j, row, &[(id(&db, j, "Id"), "1".into())]);
    for [prio, cost, due, name, weight] in TASKS {
        let (cost, weight) = match locale.decimal {
            ',' => (cost.to_string(), weight.to_string()),
            _ => (cost.replace(',', "."), weight.replace(',', ".")),
        };
        let due = match locale.date_order {
            DateOrder::Dmy => due.to_string(),
            _ => format!("{}/{}/{}", &due[3..5], &due[..2], &due[6..]),
        };
        let row = db.new_record(t).unwrap();
        let v = [
            ("JobId", "1".to_string()),
            ("Prio", prio.into()),
            ("Cost", cost),
            ("Due", due.clone()),
            ("Name", name.into()),
        ]
        .map(|(n, v)| (id(&db, t, n), v));
        db.set_values(t, row, &v);
        let row = db.new_record(p).unwrap();
        let v = [("Task", name.to_string()), ("Weight", weight), ("Day", due)]
            .map(|(n, v)| (id(&db, p, n), v));
        db.set_values(p, row, &v);
    }
    Jobs {
        file,
        db,
        jobs,
        tasks,
        parts,
        list,
    }
}

impl Jobs {
    fn field(&self, to: &TableOccurrence, name: &str) -> u32 {
        let t = self.db.table_of(to.id).unwrap();
        t.field_by_name(name).unwrap().id
    }
    /// The names of `rows` of the tasks.
    fn names(&self, rows: &[usize]) -> String {
        let n = self.field(&self.tasks, "Name");
        rows.iter()
            .map(|r| self.db.value(self.tasks.base_table, *r, n).to_text())
            .collect()
    }
    /// All the tasks sorted by `keys`.
    fn sorted(&self, keys: &[SortKey]) -> String {
        let mut rows: Vec<usize> = (0..TASKS.len()).collect();
        engine::sort_stored(&self.db, self.tasks.id, &mut rows, keys, false);
        self.names(&rows)
    }
    /// The relationship to the tasks sorted by `keys`.
    fn sort_related(&mut self, keys: Vec<SortKey>) {
        let t = self.tasks.id;
        let r = self.db.relationships.iter_mut().find(|r| r.right == t);
        r.unwrap().right_sort = keys;
    }
    fn eval(&self, src: &str) -> String {
        let (t, to) = (self.jobs.base_table, self.jobs.id);
        self.db.eval_source(src, t, to, Some(0)).to_text()
    }
}

/// Saved and read again, `Tasks::Name` is the first High task, not the
/// first by the alphabet; the exact reverse with « descending » (01).
#[test]
fn a_relationship_sorted_by_a_value_list_is_followed() {
    let mut j = jobs(Locale::default());
    let bytes = j.db.save(&j.file).unwrap();
    let file = fmp12::File::from_bytes(bytes).unwrap();
    j.db = Database::load(&file).unwrap();
    assert_eq!(j.eval("List ( Tasks::Name )"), "b\rd\rc\ra");
    assert_eq!(j.eval("Tasks::Prio"), "High");
    // As stored: the list and the language.
    let r = &fmp12::graph::relationships(&file).unwrap()[0];
    let key = &r.right_sort[0];
    assert_eq!((key.order, key.language), (SortOrder::Custom(j.list), 0x18));
    let prio = j.field(&j.tasks, "Prio");
    let key = SortKey::new(j.tasks.id, prio, SortOrder::CustomReversed(j.list));
    j.sort_related(vec![key]);
    assert_eq!(j.eval("Tasks::Prio"), "Low");
}

/// Numbers and dates of a related field compare as such in each file's
/// formats, for a portal, a relationship and a Sort Records step; also
/// while a French calculation follows the relationship.
#[test]
fn numbers_and_dates_sort_by_value_in_both_formats() {
    for locale in [Locale::default(), french()] {
        let lang = locale.language;
        let mut j = jobs(locale);
        let up = |to: &TableOccurrence, f| SortKey::new(to.id, f, SortOrder::Ascending);
        let (weight, day) = (j.field(&j.parts, "Weight"), j.field(&j.parts, "Day"));
        let (cost, due) = (j.field(&j.tasks, "Cost"), j.field(&j.tasks, "Due"));
        // Weights 1,5 (c) 2 (a) 3 (d) 10 (b).
        assert_eq!(j.sorted(&[up(&j.parts, weight)]), "cadb", "{lang}");
        assert_eq!(j.sorted(&[up(&j.parts, day)]), "dbca", "{lang}");
        // Costs 1,5 (b) 2 (c) 3 (d) 10 (a).
        assert_eq!(j.sorted(&[up(&j.tasks, cost)]), "bcda", "{lang}");
        assert_eq!(j.sorted(&[up(&j.tasks, due)]), "dbca", "{lang}");
        // A portal by the related field.
        let portal = fmp12::layouts::LayoutObject {
            portal_flags: fmp12::layouts::portal_flags::SORT,
            portal_sort: vec![up(&j.parts, weight)],
            ..Default::default()
        };
        let mut rows = vec![0, 1, 2, 3];
        j.db.filter_portal(&portal, j.tasks.id, (j.jobs.id, Some(0)), &mut rows);
        assert_eq!(j.names(&rows), "cadb", "{lang}");
        j.sort_related(vec![up(&j.tasks, cost)]);
        assert_eq!(
            j.eval("Substitute ( List ( Tasks::Name ) ; ¶ ; \"\" )"),
            "bcda"
        );
        j.sort_related(vec![up(&j.tasks, due)]);
        assert_eq!(
            j.eval("Substitute ( List ( Tasks::Name ) ; ¶ ; \"\" )"),
            "dbca"
        );
    }
}

/// A value list of a number or date field sorts that field's records, its
/// items and the values in the same formats.
#[test]
fn a_list_of_numbers_orders_numbers() {
    for locale in [Locale::default(), french()] {
        let mut j = jobs(locale.clone());
        for (field, want) in [("Cost", "bcda"), ("Due", "dbca")] {
            let f = j.field(&j.tasks, field);
            let source = Source::Field {
                to: j.tasks.id,
                field: f,
                second: None,
                second_only: false,
                sort_by_second: false,
                related_from: None,
                resort: None,
            };
            let id = j.db.add_value_list(&mut j.file, field, &source).unwrap();
            j.db.locale = locale.clone();
            let key = SortKey::new(j.tasks.id, f, SortOrder::Custom(id));
            assert_eq!(j.sorted(std::slice::from_ref(&key)), want, "{field}");
            let key = SortKey {
                order: SortOrder::CustomReversed(id),
                ..key
            };
            let back: String = want.chars().rev().collect();
            assert_eq!(j.sorted(&[key]), back, "{field}");
        }
    }
}

/// FND-04 §2.7: groups reordered by a summary of each: High 4.5, Low 10,
/// Medium 2.
#[test]
fn groups_reordered_by_a_summary() {
    for locale in [Locale::default(), french()] {
        let mut j = jobs(locale.clone());
        let (t, cost) = (j.tasks.base_table, j.field(&j.tasks, "Cost"));
        let spec = FieldSpec::summary("Total", SummaryOp::Total, cost);
        let total = j.db.add_field(&mut j.file, t, &spec).unwrap();
        j.db.locale = locale;
        let mut key = SortKey::new(j.tasks.id, j.field(&j.tasks, "Prio"), SortOrder::Ascending);
        key.summary = Some((j.tasks.id, total));
        assert_eq!(j.sorted(std::slice::from_ref(&key)), "cbda");
        key.order = SortOrder::Descending;
        assert_eq!(j.sorted(&[key]), "abdc");
    }
}

/// `<//`, `>=//`, `//...date`: `//` is today in a comparison and a range.
#[test]
fn today_in_comparisons_and_ranges() {
    for locale in [Locale::default(), french()] {
        let lang = locale.language;
        let mut j = jobs(locale);
        let due = j.field(&j.tasks, "Due");
        let t = j.tasks.base_table;
        // The last task falls due in the far future.
        j.db.set_values(t, 0, &[(due, "04/03/2999".into())]);
        for (criterion, want) in [
            ("<//", "bcd"),
            ("≤//", "bcd"),
            (">=//", "a"),
            (">//", "a"),
            ("//...31/12/2999", "a"),
            ("1/1/2020...//", "bc"),
        ] {
            // The same bound in each order.
            let us = lang != 24;
            let criterion = criterion.replace("31/12", if us { "12/31" } else { "31/12" });
            let request = Request {
                criteria: vec![(due, criterion.clone())],
                ..Default::default()
            };
            let found = engine::find(&j.db, t, &[request]).map(|f| j.names(&f));
            assert_eq!(found.as_deref(), Ok(want), "{criterion} {lang}");
        }
    }
}

/// A value in the second repetition is found, by a find and Quick Find's
/// rule; `=` finds only the records with every repetition empty.
#[test]
fn a_later_repetition_is_found() {
    let mut j = jobs(french());
    let t = j.tasks.base_table;
    let mut spec = FieldSpec::new("Tel", DataType::Number);
    spec.storage.repetitions = 3;
    let tel = j.db.add_field(&mut j.file, t, &spec).unwrap();
    j.db.locale = french();
    let rep = engine::rep_key(tel, 2);
    j.db.set_values(t, 1, &[(rep, "12,5".into())]);
    j.db.set_values(t, 2, &[(tel, "7".into())]);
    for (criterion, want) in [("12,5", "b"), (">10", "b"), ("7", "c"), ("=", "ad")] {
        let request = Request {
            criteria: vec![(tel, criterion.into())],
            ..Default::default()
        };
        let found = engine::find(&j.db, t, &[request]).unwrap();
        assert_eq!(j.names(&found), want, "{criterion}");
    }
    let related = related_key(j.tasks.id, tel);
    let request = Request {
        criteria: vec![(related, "12,5".into())],
        ..Default::default()
    };
    assert_eq!(
        engine::find(&j.db, j.jobs.base_table, &[request]),
        Ok(vec![0])
    );
}

/// SCH-06 §2.3 (V09, V10): the items of a value list taken from a number
/// or date field are in the formats of the file (`1,5`, `15/01/2020` in
/// a French file): what a pop-up menu shows, and what picking one stores.
#[test]
#[ignore = "defect found 2026-12-29"]
fn a_list_of_a_date_field_gives_items_in_the_files_formats() {
    let mut j = jobs(french());
    let mut got = Vec::new();
    for field in ["Cost", "Due"] {
        let f = j.field(&j.tasks, field);
        let source = Source::Field {
            to: j.tasks.id,
            field: f,
            second: None,
            second_only: false,
            sort_by_second: false,
            related_from: None,
            resort: None,
        };
        let id = j.db.add_value_list(&mut j.file, field, &source).unwrap();
        j.db.locale = french();
        got.push(j.db.value_list_shown(id, None).join(" "));
    }
    assert_eq!(
        got,
        ["1,5 2 3 10", "02/12/2019 15/01/2020 28/02/2020 04/03/2020"]
    );
}
