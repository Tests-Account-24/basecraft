//! Large tables: the work grows with the records, not with their square
//! (counted in field values read, [`crate::work`]), and gives what the
//! record by record way gives.

use calc::Value;
use calc::collate::Language;
use fmp12::graph::{JoinOp, Predicate};

use crate::import::{Mode, Options, import};
use crate::tests::{AMOUNT, BORN, CITY, NAME, PETS, T, by, field, sample, summary_field};
use crate::{Database, Order, Request, related_key, work};

/// `n` people `p0`…, `m` pets each owned by one of them.
fn large(n: usize, m: usize) -> Database {
    let mut db = sample();
    let t = &mut db.tables[0];
    t.records.clear();
    for i in 0..n {
        let r = t.new_record();
        t.records[r].values = [
            (NAME, format!("p{i}")),
            (AMOUNT, format!("{}", i % 7)),
            (CITY, format!("c{}", i % 10)),
        ]
        .into();
    }
    let t = &mut db.tables[1];
    t.records.clear();
    for i in 0..m {
        let r = t.new_record();
        t.records[r].values = [(1, format!("P{}", i * 3 % n)), (2, format!("pet{i}"))].into();
    }
    db
}

#[test]
fn relationships_through_the_index_match_the_scan() {
    let keys = [
        "",
        "Ada",
        "ADA",
        "ada ",
        "Straße",
        "STRASSE",
        "éa",
        "EA",
        "7",
        "07",
        "7.0",
        "7,0",
        "-0",
        "0",
        ".5",
        "0.50",
        "x7",
        "Ada\r7",
        "7\rBob\r\rAda",
        "\r",
        "1e3",
        "1000",
        "1/2/2024",
        "1/02/2024",
        "a7b0",
        "12345678901234567890",
        "12345678901234567891",
    ];
    // Text, number, date, time, timestamp on each side.
    for left in 1..=5 {
        for right in 1..=5 {
            let mut db = sample();
            for (t, f, ty) in [(0, NAME, left), (1, 1, right)] {
                let i = db.tables[t].fields.iter().position(|x| x.id == f).unwrap();
                db.tables[t].fields[i] = crate::tests::field(f, "Key", 1, ty);
                db.tables[t].records.clear();
                for k in keys {
                    let r = db.tables[t].new_record();
                    db.tables[t].records[r].values.insert(f, k.into());
                }
            }
            for (r, key) in keys.iter().enumerate() {
                // A copy has no index: its first lookup reads every record.
                let scan = db.clone().related(T, r, PETS);
                db.related(T, r, PETS);
                let (_, indexed) = work::reads(|| db.related(T, r, PETS));
                assert_eq!(indexed, scan, "{left}/{right}: {key:?}");
            }
        }
    }
}

#[test]
fn a_find_and_a_sort_on_a_related_field_read_each_record_a_few_times() {
    let (n, m) = (2000, 1000);
    let db = large(n, m);
    let req = Request {
        criteria: vec![(related_key(PETS, 2), "pet7".into())],
        omit: false,
    };
    let (reads, found) = work::reads(|| crate::find(&db, T, &[req]).unwrap());
    assert!(found.contains(&21) && found.len() < 1000, "{found:?}");
    assert!(reads < 12 * (n + m) as u64, "{reads} values read");

    let mut found: Vec<usize> = (0..n).collect();
    let key = [(related_key(PETS, 2), fmfind::sort::Order::Ascending)];
    let (reads, ()) = work::reads(|| crate::sort_from(&db, T, &mut found, &key, false));
    assert!(reads < 12 * (n + m) as u64, "{reads} values read");
    // A record written: the next lookups see it.
    let mut db = db;
    assert!(db.related(T, 2, PETS).is_empty());
    db.tables[1].records[0].values.insert(1, "p2".into());
    assert_eq!(db.related(T, 2, PETS), [0]);
    assert_eq!(db.related(T, 2, PETS), [0]);
    assert!(db.related(T, 0, PETS).is_empty());
}

/// A relationship sorted by a value list of a field: the list is read once,
/// not for each record the relationship is followed from, and again once a
/// record or the list changed.
#[test]
fn a_sort_by_a_field_s_value_list_reads_the_list_once() {
    use fmp12::graph::SortKey;
    use fmp12::scripts::SortOrder;
    use fmp12::valuelists::{Source, ValueList};
    let (n, m) = (200, 2000);
    let mut db = large(n, m);
    let list = |field| Source::Field {
        to: PETS,
        field,
        second: None,
        second_only: false,
        sort_by_second: false,
        related_from: None,
        resort: None,
    };
    db.value_lists.push(ValueList {
        id: 1,
        name: "Pets".into(),
        source: list(2),
        raw: Vec::new(),
    });
    db.relationships[0].right_sort = vec![SortKey::new(PETS, 2, SortOrder::Custom(1))];
    let all =
        |db: &Database| -> Vec<Vec<usize>> { (0..n).map(|r| db.related(T, r, PETS)).collect() };
    // A copy keeps nothing.
    let fresh = |db: &Database| all(&db.clone());
    let (reads, sets) = work::reads(|| all(&db));
    assert!(reads < 12 * (n + m) as u64, "{reads} values read");
    assert_eq!(sets[0].len(), 10);
    let first = sets[0][0];
    let last = sets[0][9];
    db.tables[1].records[last].values.insert(2, "a".into());
    assert_eq!(db.related(T, 0, PETS)[..2], [last, first]);
    assert_eq!(all(&db), fresh(&db));
    // The list of another field: the owners tie, in creation order.
    db.value_lists[0].source = list(1);
    assert_eq!(all(&db), fresh(&db));
}

/// A list of related values only, asked for on each record (a List view
/// scrolled through): the related records alone are read.
#[test]
fn a_list_of_related_values_reads_the_related_records() {
    use fmp12::valuelists::{Source, ValueList};
    let (n, m) = (2000, 2000);
    let mut db = large(n, m);
    db.value_lists.push(ValueList {
        id: 1,
        name: "Pets".into(),
        source: Source::Field {
            to: PETS,
            field: 2,
            second: Some((PETS, 1)),
            second_only: true,
            sort_by_second: false,
            related_from: Some(T),
            resort: None,
        },
        raw: Vec::new(),
    });
    let (reads, listed) = work::reads(|| {
        let all = (0..n).map(|r| {
            let at = db.value_list_record(1, Some((T, r)));
            db.value_list_labels(1, at);
            db.value_list_shown(1, at).len()
        });
        all.sum::<usize>()
    });
    assert!(listed > 0);
    assert!(reads < 12 * (n + m) as u64, "{reads} values read");
}

/// Another predicate next to the `=`, and one without any.
#[test]
fn other_predicates_are_still_checked() {
    use fmp12::graph::JoinOp;
    let mut db = large(20, 60);
    let more = |op| Predicate {
        op,
        left_field: CITY,
        right_field: 2,
    };
    for ops in [vec![JoinOp::Less], vec![JoinOp::Cartesian]] {
        db.relationships[0].predicates.truncate(1);
        db.relationships[0]
            .predicates
            .extend(ops.into_iter().map(more));
        db.joins = Default::default();
        for r in 0..20 {
            let scan = db.clone().related(T, r, PETS);
            assert!(!scan.is_empty());
            assert_eq!(db.related(T, r, PETS), scan);
        }
    }
    db.relationships[0].predicates.remove(0);
    assert_eq!(db.related(T, 0, PETS).len(), 60);
}

#[test]
fn an_export_works_a_summary_out_once() {
    let n = 1500;
    let mut db = large(n, 1);
    let total = summary_field(&mut db, fmp12::schema::SummaryOp::Total, AMOUNT);
    let part = summary_field(&mut db, fmp12::schema::SummaryOp::FractionOfTotal, AMOUNT);
    db.tables[0].fields.iter_mut().for_each(|f| {
        if f.id == total {
            f.name = "Sum".into();
        } else if f.id == part {
            f.name = "Part".into();
        }
    });
    let found: Vec<usize> = (0..n).collect();
    let opts = crate::export::Options {
        format: crate::export::Format::Csv,
        fields: vec!["Name".into(), "Sum".into(), "Part".into()],
        ..Default::default()
    };
    let (reads, out) =
        work::reads(|| crate::export::export(&db, T, &found, None, "", &opts).unwrap());
    assert!(reads < 10 * n as u64, "{reads} values read");
    let out = String::from_utf8(out).unwrap();
    let at = |r: usize, f| crate::summary_at(&db, T, f, r, &found, &[]).to_text();
    let line = format!("\"p5\",\"{}\",\"{}\"", at(5, total), at(5, part));
    assert_eq!(out.lines().nth(5).unwrap().replace("\",.", "\",\"."), line);
}

#[test]
fn deleting_many_records_is_deleting_each() {
    let mut db = large(600, 900);
    db.relationships[0].raw = vec![fmp12::graph::RIGHT_DELETE];
    // The pets' other half goes with them: a chain back to other people.
    let mut back = db.relationships[0].clone();
    back.predicates[0].left_field = CITY;
    back.predicates[0].right_field = 2;
    back.raw = vec![fmp12::graph::LEFT_DELETE];
    db.occurrences
        .extend(db.occurrences.clone().into_iter().map(|mut o| {
            o.id += 100;
            o
        }));
    (back.left, back.right) = (T + 100, PETS + 100);
    db.relationships.push(back);
    db.tables[1].records[4].values.insert(2, "c3".into());
    let gone: Vec<usize> = (0..600).filter(|i| i % 2 == 0).collect();
    let left = |db: &Database| -> Vec<Vec<u32>> {
        let ids = |t: &crate::Table| t.records.iter().map(|r| r.id).collect();
        db.tables.iter().map(ids).collect()
    };
    let mut one = db.clone();
    for r in &gone {
        let id = db.tables[0].records[*r].id;
        if let Some(i) = one.tables[0].records.iter().position(|x| x.id == id) {
            one.delete_record(T, i);
        }
    }
    let (reads, out) = work::reads(|| db.delete_records(T, &gone));
    assert_eq!(left(&db), left(&one));
    assert_eq!(out.len(), 1500 - left(&db).concat().len());
    // `c3` people went through the chain, odd ones included (pet 4 is p12's).
    assert!(db.tables[0].records.iter().all(|r| r.values[&CITY] != "c3"));
    assert!(reads < 12 * 1500, "{reads} values read");
}

/// Rows of an import: each finds its record, and is validated, without
/// reading the table again.
#[test]
fn an_import_reads_the_table_once() {
    let n = 1499;
    let mut db = large(n, n);
    let r = db.tables[1].new_record();
    db.tables[1].records[r].values.insert(1, "added".into());
    db.value_lists.push(fmp12::valuelists::ValueList {
        id: 1,
        name: "Owners".into(),
        source: fmp12::valuelists::Source::Field {
            to: PETS,
            field: 1,
            second: None,
            second_only: false,
            sort_by_second: false,
            related_from: None,
            resort: None,
        },
        raw: Vec::new(),
    });
    // Name: unique, and one of the pets' owners (a value list).
    let o = &mut db.tables[0].fields[0].def;
    o.options.resize(26, 0);
    o.options[14] |= 1 | 1 << 2;
    o.options[15] |= 1 << 4;
    o.value_list_raw = vec![2, 1, 1];
    assert_eq!(o.validation_value_list(), Some(1));
    assert!(o.validation().unique && o.validation().always);
    let rows: Vec<Vec<String>> = std::iter::once(vec!["Name".into(), "City".into()])
        .chain((0..n).map(|i| vec![format!("P{i}"), format!("new{i}")]))
        .chain([
            vec!["".into(), "none".into()],
            vec!["added".into(), "x".into()],
            vec!["ADDED".into(), "twice".into()],
        ])
        .collect();
    let opts = Options {
        first_row_names: true,
        mode: Mode::Update {
            match_fields: vec!["Name".into()],
            add_remaining: true,
        },
        ..Default::default()
    };
    let found: Vec<usize> = (0..n).rev().collect();
    let (reads, rep) = work::reads(|| import(&mut db, T, &found, rows, &opts).unwrap());
    assert!(reads < 20 * n as u64, "{reads} values read");
    assert_eq!(rep.updated.len(), n);
    // The empty key adds; `added` too, then `ADDED` is no longer unique.
    assert_eq!(rep.added.len(), 2);
    assert_eq!((rep.errors.len(), rep.skipped), (1, 1));
    assert_eq!(rep.errors[0].rule, crate::Rule::Unique);
    let t = &db.tables[0];
    assert_eq!(t.records[9].values[&NAME], "P9");
    assert_eq!(t.records[9].values[&CITY], "new9");
    assert_eq!(t.records.len(), n + 2);
}

/// Two records with the same match value are both updated, in the found
/// set's order; one outside the found set is not.
#[test]
fn an_import_updates_every_match_of_the_found_set() {
    let mut db = large(6, 1);
    for (r, v) in [(0, "k"), (2, "K"), (4, "k"), (5, "k")] {
        db.tables[0].records[r].values.insert(NAME, v.into());
    }
    let rows = vec![vec!["k".into(), "9".into()], vec!["q".into(), "1".into()]];
    let opts = Options {
        mapping: crate::import::Mapping::ByOrder(vec!["Name".into(), "Amount".into()]),
        mode: Mode::Update {
            match_fields: vec!["Name".into()],
            add_remaining: false,
        },
        ..Default::default()
    };
    let rep = import(&mut db, T, &[4, 2, 1, 0], rows, &opts).unwrap();
    assert_eq!(
        (rep.updated, rep.skipped),
        ([4, 2, 0].map(|r| db.tables[0].records[r].id).to_vec(), 1)
    );
    assert_eq!(db.value(T, 5, AMOUNT), Value::int(5));
    let mut found = vec![0, 1, 2];
    crate::sort(&db, T, &mut found, &[(AMOUNT, Order::Ascending)]);
    assert_eq!(found, [1, 0, 2]);
}

/// Pseudo-random numbers, the same on each run.
struct Dice(u64);
impl Dice {
    fn roll(&mut self, n: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.0 >> 33) as usize % n
    }
    fn pick<'a>(&mut self, l: &[&'a str]) -> &'a str {
        l[self.roll(l.len())]
    }
}

const TEXTS: [&str; 9] = ["", "", "a", "A", "é", "b\rc", "10", "9", "zz"];
const NUMBERS: [&str; 9] = ["", "", "1", "1.0", "-3", "007", "2,5", "2.5", "x"];
const DATES: [&str; 7] = [
    "",
    "",
    "1/2/2024",
    "01/02/2024",
    "3/1/2023",
    "12/31/2025",
    "?",
];
const TIMES: [&str; 5] = ["", "8:30", "8:30:00", "23:59:59", "0:00"];

/// Values of a field of data type `ty` (text, number, date, time); `clean`:
/// none of another type.
fn values(ty: u8, clean: bool) -> Vec<&'static str> {
    let all: &[&str] = match ty {
        1 => &TEXTS,
        2 => &NUMBERS,
        3 => &DATES,
        _ => &TIMES,
    };
    let bad = |v: &&str| !clean || !["x", "?"].contains(v);
    all.iter().copied().filter(bad).collect()
}

/// "Copy next lower / higher value" through the kept order gives what
/// reading every record gives, whatever the match fields hold.
#[test]
fn the_nearest_value_through_the_index_is_the_scans() {
    let mut dice = Dice(7);
    let mut ordered = 0;
    for (left, right, clean) in (1..=4)
        .flat_map(|l| (1..=4).map(move |r| (l, r)))
        .flat_map(|(l, r)| [(l, r, true), (l, r, false)])
    {
        let mut db = sample();
        for (t, f, ty) in [(0, NAME, left), (1, 1, right)] {
            let i = db.tables[t].fields.iter().position(|x| x.id == f).unwrap();
            db.tables[t].fields[i] = field(f, "Key", 1, ty);
            db.tables[t].records.clear();
            let of = values(ty, clean);
            for _ in 0..25 {
                let r = db.tables[t].new_record();
                db.tables[t].records[r]
                    .values
                    .insert(f, dice.pick(&of).into());
            }
        }
        let hops = db.path(T, PETS).unwrap();
        for step in 0..6 {
            for (r, lower) in (0..25).flat_map(|r| [(r, true), (r, false)]) {
                // A copy has no index: its first lookup reads every record.
                let scan = db.clone().nearest(&hops, r, lower);
                db.nearest(&hops, r, lower);
                let (reads, kept) = work::reads(|| db.nearest(&hops, r, lower));
                ordered += usize::from(reads < 3 && scan.is_some());
                let key = db.value(T, r, NAME);
                assert_eq!(kept, scan, "{left}/{right} {clean} {lower}: {key:?}");
            }
            // The next lookups see each kind of write.
            let at = dice.roll(db.tables[1].records.len());
            let v = dice.pick(&values(right, clean)).to_string();
            match step % 3 {
                0 => db.set_values(PETS, at, &[(1, v)]),
                1 => drop(db.delete_record(PETS, at)),
                _ => {
                    let r = db.new_record(PETS).unwrap();
                    db.set_values(PETS, r, &[(1, v)]);
                }
            }
        }
    }
    assert!(ordered > 1000, "{ordered} answered by the index");
}

/// Lookups of many records read the other table a few times, not once each.
#[test]
fn nearest_lookups_read_the_table_a_few_times() {
    let n = 2000;
    let db = large(n, n);
    let hops = db.path(T, PETS).unwrap();
    let (reads, _) = work::reads(|| {
        for r in 0..n {
            db.nearest(&hops, r, r % 2 == 0);
        }
    });
    assert!(reads < 5 * n as u64, "{reads} values read");
}

/// A table related to itself, written record after record: what each
/// lookup and each related set gives is what reading every record gives,
/// with one criterion and with several.
#[test]
fn indexes_follow_the_records_written() {
    let mut dice = Dice(3);
    let n = 2500;
    let mut db = sample();
    let mut other = db.occurrences[0].clone();
    (other.id, other.name) = (T + 100, "Same".into());
    let to = other.id;
    db.occurrences.push(other);
    let mut rel = db.relationships[0].clone();
    (rel.left, rel.right) = (T, to);
    let equal = |f| Predicate {
        op: JoinOp::Equal,
        left_field: f,
        right_field: f,
    };
    db.relationships = vec![rel];
    let t = &mut db.tables[0];
    t.records.clear();
    for i in 0..n {
        let r = t.new_record();
        t.records[r].values = [
            (NAME, format!("p{:04}", dice.roll(9000))),
            (AMOUNT, format!("{}", dice.roll(9000))),
            (CITY, format!("c{}", i % 2)),
        ]
        .into();
    }
    for keys in [
        vec![NAME],
        vec![AMOUNT],
        vec![CITY, NAME],
        vec![CITY, AMOUNT],
    ] {
        db.relationships[0].predicates = keys.iter().map(|k| equal(*k)).collect();
        db.joins = Default::default();
        let hops = db.path(T, to).unwrap();
        let mut read = 0;
        for step in 0..60 {
            let r = dice.roll(db.tables[0].records.len());
            let value = match keys.last() {
                Some(&NAME) => format!("p{:04}", dice.roll(9000)),
                _ => format!("{}", dice.roll(9000)),
            };
            match step % 20 {
                7 => drop(db.delete_record(T, r)),
                9 => {
                    let r = db.new_record(T).unwrap();
                    db.set_values(T, r, &[(CITY, "c1".into())]);
                }
                11 => db.set_values(T, r, &[(CITY, "".into())]),
                13 => db.set_values(T, r, &[(CITY, "C0".into()), (NAME, "".into())]),
                _ => db.set_values(T, r, &[(*keys.last().unwrap(), value)]),
            }
            let r = r.min(db.tables[0].records.len() - 1);
            let lower = step % 2 == 0;
            // A copy has no index: its first lookup reads every record.
            let scan = db.clone();
            let (reads, got) = work::reads(|| (db.nearest(&hops, r, lower), db.related(T, r, to)));
            assert_eq!(got.0, scan.nearest(&hops, r, lower), "{keys:?} {step}");
            assert_eq!(got.1, scan.related(T, r, to), "{keys:?} {step}");
            read += u64::from(reads < 40);
        }
        // All but the first, and those after a record is deleted.
        assert!(
            read > 45,
            "{keys:?}: {read} lookups without reading them all"
        );
    }
}

/// A large related set is kept: only the records written since are read.
#[test]
fn a_large_related_set_follows_the_records_written() {
    let mut dice = Dice(5);
    let mut db = large(3, 0);
    for i in 0..2400 {
        let r = db.tables[1].new_record();
        db.tables[1].records[r].values = [(1, format!("P{}", i % 2))].into();
    }
    let mut kept = 0;
    for step in 0..60 {
        let r = dice.roll(db.tables[1].records.len());
        match step % 12 {
            5 => drop(db.delete_record(PETS, r)),
            6 => {
                let r = db.new_record(PETS).unwrap();
                db.set_values(PETS, r, &[(1, "p0".into())]);
            }
            // This side's match value.
            8 => db.set_values(T, 1, &[(NAME, dice.pick(&["p1", "p0", "x"]).into())]),
            _ => db.set_values(PETS, r, &[(1, dice.pick(&["p0", "P1", "q", ""]).into())]),
        }
        for r in 0..3 {
            let scan = db.clone().related(T, r, PETS);
            let (reads, set) = work::reads(|| db.related(T, r, PETS));
            assert_eq!(set, scan, "{step}: {r}");
            kept += usize::from(reads < 20 && set.len() > 1000);
        }
    }
    assert!(kept > 60, "{kept} sets kept");
}

/// GetSummary while the table summarised is written, and of a calculation
/// evaluated when read: a group or a field's values are read, not the
/// whole table for each record.
#[test]
fn summaries_follow_the_records_written() {
    let n = 5000;
    let mut db = large(n, 1);
    let total = summary_field(&mut db, fmp12::schema::SummaryOp::Total, AMOUNT);
    let mut f = field(71, "Thrice", 2, 2);
    f.calc = Some("${Amount} * 3".into());
    db.tables[0].fields.push(f);
    let thrice = summary_field(&mut db, fmp12::schema::SummaryOp::Total, 71);
    for (i, r) in db.tables[0].records.iter_mut().enumerate() {
        r.values.insert(CITY, format!("c{:03}", i / 20));
    }
    let found: Vec<usize> = (0..n).collect();
    let group = |db: &Database, f, r| {
        crate::summary::kept_group(db, (T, f), 0, r, &found, &by(&[CITY])).to_text()
    };
    group(&db, total, 0);
    let (reads, ()) = work::reads(|| {
        for r in 0..200 {
            db.set_values(T, r * 20, &[(AMOUNT, "1000".into())]);
            let sum: usize = (r * 20 + 1..r * 20 + 20).map(|i| i % 7).sum();
            assert_eq!(group(&db, total, r * 20), (1000 + sum).to_string());
        }
    });
    assert!(reads < 200 * 60, "{reads} values read");
    let (reads, ()) = work::reads(|| {
        for r in 0..200 {
            group(&db, thrice, r);
        }
    });
    assert!(reads < 5 * n as u64, "{reads} values read");
}

/// What a calculation reads of summary field `f` on record `r`: the field
/// itself, and GetSummary by each field.
fn asked(db: &Database, f: u32, r: usize, found: &[usize], sort: &[u32]) -> Vec<Value> {
    let t = db.table(T).unwrap();
    let name = |f: u32| t.field(f).unwrap().name.clone();
    let scope = crate::Scope {
        found: Some(crate::FoundSet {
            table: T,
            records: found,
            sort: &by(sort),
        }),
        self_value: None,
    };
    let get = |by| format!("GetSummary ( {} ; {} )", name(f), name(by));
    [name(f), get(f), get(CITY), get(BORN)]
        .iter()
        .map(|src| db.eval_source_in(src, T, T, Some(r), &scope).unwrap())
        .collect()
}

/// The same, each worked out from the records.
fn worked_out(db: &Database, f: u32, r: usize, found: &[usize], sort: &[u32]) -> Vec<Value> {
    let group = |by: u32| {
        let level = sort.iter().position(|s| *s == by);
        let at = found.iter().position(|x| *x == r);
        let (Some(level), Some(at)) = (level, at) else {
            return Value::empty();
        };
        let sort = crate::tests::by(sort);
        let g = crate::groups(db, T, found, &sort[..=level]);
        let g = g.into_iter().find(|g| g.contains(&at)).unwrap();
        crate::summarize_sorted(db, T, f, &found[g], found, &sort)
    };
    vec![
        crate::summary_at(db, T, f, r, found, &by(sort)),
        crate::summarize(db, T, f, found, found),
        group(CITY),
        group(BORN),
    ]
}

/// Summary fields and GetSummary kept from one record to the next are what
/// the records give, after each kind of change.
#[test]
fn kept_summaries_are_the_records_summaries() {
    use crate::summary::tests::option_summary;
    let mut dice = Dice(11);
    let mut db = sample();
    let twice = 70;
    let mut f = field(twice, "Twice", 2, 2);
    f.calc = Some("${Amount} * 2 + $$add".into());
    db.tables[0].fields.push(f);
    // One that is evaluated when read too, from this record and others.
    let thrice = 71;
    let mut f = field(thrice, "Thrice", 2, 2);
    f.calc = Some("${Amount} * 3 + Count ( ${Pets}::${Owner} )".into());
    f.context = T;
    db.tables[0].fields.push(f);
    assert!(db.steady(T, thrice) && !db.steady(T, twice));
    // Amount and Born hold two repetitions.
    for f in &mut db.tables[0].fields {
        if [AMOUNT, BORN].contains(&f.id) {
            f.def.options.resize(26, 0);
            f.def.options[25] = 2;
        }
    }
    let mut sums = Vec::new();
    // (FORMAT.md §5) every operation, with and without their options.
    for op in [1, 2, 3, 4, 5, 6, 7, 9] {
        for flags in [0, 1, 2, 3] {
            let of = [AMOUNT, BORN, NAME, twice, thrice][sums.len() % 5];
            let name = format!("S{op}x{flags}");
            sums.push(option_summary(&mut db, &name, op, of, flags, CITY));
        }
    }
    let row = |db: &mut Database, r: usize, dice: &mut Dice| {
        let v = [
            (NAME, dice.pick(&TEXTS)),
            (AMOUNT, dice.pick(&NUMBERS)),
            (crate::rep_key(AMOUNT, 2), dice.pick(&NUMBERS)),
            (CITY, dice.pick(&TEXTS)),
            (BORN, dice.pick(&DATES)),
        ];
        db.set_values(T, r, &v.map(|(f, v)| (f, v.to_string())));
    };
    for _ in 0..15 {
        let r = db.new_record(T).unwrap();
        row(&mut db, r, &mut dice);
    }
    let before = db.tables[0].records.clone();
    let mut found: Vec<usize> = (0..db.tables[0].records.len()).collect();
    let mut sort = Vec::new();
    for step in 0..60 {
        let n = db.tables[0].records.len();
        match step % 10 {
            0 | 5 | 8 => row(&mut db, dice.roll(n), &mut dice),
            1 => {
                db.delete_record(T, dice.roll(n));
            }
            2 => {
                let r = db.new_record(T).unwrap();
                row(&mut db, r, &mut dice);
            }
            // A find.
            3 => found = (0..n).filter(|_| dice.roll(3) > 0).collect(),
            // A sort.
            4 => sort = vec![CITY, BORN],
            6 => sort = vec![BORN],
            // A revert.
            7 => db.tables[0].records = before.clone(),
            _ => {
                let owner = dice.pick(&["Ada", "b", "zz"]).to_string();
                db.set_values(PETS, dice.roll(3), &[(1, owner)]);
                let v = Value::int(step);
                db.windows.globals.insert(("$$add".into(), 1), v);
            }
        }
        let n = db.tables[0].records.len();
        found.retain(|r| *r < n);
        if step % 10 == 9 {
            sort.clear();
        }
        let keys: Vec<_> = sort.iter().map(|f| (*f, Order::Ascending)).collect();
        crate::sort(&db, T, &mut found, &keys);
        for &f in &sums {
            for r in [0, n / 2, n - 1] {
                let plain = worked_out(&db, f, r, &found, &sort);
                for _ in 0..2 {
                    let kept = asked(&db, f, r, &found, &sort);
                    assert_eq!(kept, plain, "step {step}, field {f}, record {r}");
                }
            }
        }
    }
}

/// GetSummary and a running total on every record of a found set.
#[test]
fn summaries_on_each_record_read_the_table_a_few_times() {
    let n = 2000;
    let mut db = large(n, 1);
    let total = summary_field(&mut db, fmp12::schema::SummaryOp::Total, AMOUNT);
    let mut found: Vec<usize> = (0..n).collect();
    crate::sort(&db, T, &mut found, &[(CITY, Order::Ascending)]);
    let (reads, ()) = work::reads(|| {
        for r in 0..n {
            asked(&db, total, r, &found, &[CITY]);
        }
    });
    // Some values per record are the calculations' own.
    assert!(reads < 20 * n as u64, "{reads} values read");
}

/// What one reader's summaries keep is not given to another: an account
/// that views some records only.
#[test]
fn kept_summaries_are_not_shared_between_accounts() {
    let (mut db, _) = crate::access::tests::romans_hidden(false);
    let total = summary_field(&mut db, fmp12::schema::SummaryOp::Total, AMOUNT);
    let all: Vec<usize> = (0..5).collect();
    for (full, sum) in [(true, "100"), (false, "60"), (true, "100")] {
        db.access.elevated = full;
        assert_eq!(asked(&db, total, 1, &all, &[])[0].to_text(), sum, "{full}");
    }
}

/// [`sample`] with one criterion, `Pets::Owner` `op` `People::Name`, whose
/// fields are of type and index language `target` and `current`.
fn matched(
    op: JoinOp,
    (target, values): ((u8, Language), &[&str]),
    (current, keys): ((u8, Language), &[&str]),
) -> Database {
    let mut db = sample();
    let sides = [(0, NAME, current, keys), (1, 1, target, values)];
    for (t, f, (ty, lang), values) in sides {
        let i = db.tables[t].fields.iter().position(|x| x.id == f).unwrap();
        db.tables[t].fields[i] = field(f, "Key", 1, ty);
        let code = lang.w3().unwrap().to_be_bytes();
        db.tables[t].fields[i].def.options.resize(26, 0);
        db.tables[t].fields[i].def.options[6..8].copy_from_slice(&code);
        db.tables[t].records.clear();
        for v in values {
            let r = db.tables[t].new_record();
            db.tables[t].records[r].values.insert(f, (*v).into());
        }
    }
    let rel = &mut db.relationships[0];
    (rel.left, rel.right) = (PETS, T);
    rel.predicates = vec![Predicate {
        op,
        left_field: 1,
        right_field: NAME,
    }];
    db
}

/// REL-D1 R4, R5, R8, R13: which records a relationship finds (T06, T07,
/// T10, T12, T13, T15 to T17, T39, T40).
#[test]
fn match_fields_compare_as_the_target_reads_them() {
    use JoinOp::{Equal, Greater, GreaterOrEqual, Less, NotEqual};
    let (number, date, text) = (2, 3, 1);
    let numbers = ["", "abc", "0", "5", "10"];
    let accents = ["eleve", "ELEVE", "Élève", "élève"];
    let en = Language::English;
    type Side<'a> = ((u8, Language), &'a [&'a str]);
    type Row<'a> = (JoinOp, Side<'a>, (u8, &'a str), &'a [usize]);
    let rows: [Row; 24] = [
        (Greater, ((number, en), &numbers), (number, "5"), &[4]),
        (
            NotEqual,
            ((number, en), &numbers),
            (number, "5"),
            &[1, 2, 4],
        ),
        (NotEqual, ((number, en), &numbers), (number, "abc"), &[]),
        (Equal, ((number, en), &numbers), (number, "abc"), &[]),
        (Equal, ((number, en), &numbers), (text, "abc"), &[]),
        (
            Equal,
            ((number, en), &["1\rabc", "abc"]),
            (number, "abc\r1"),
            &[0],
        ),
        (Equal, ((text, en), &["abc", "b"]), (number, "abc"), &[0]),
        // Two dates that are none.
        (
            Equal,
            ((date, en), &["2/31/2020", "x", "2/3/2020"]),
            (date, "none"),
            &[],
        ),
        (
            NotEqual,
            ((date, en), &["2/31/2020", "2/3/2020"]),
            (date, "2/3/2020"),
            &[0],
        ),
        (Equal, ((date, en), &["2/3/2020"]), (date, "2/3/2020"), &[0]),
        // The day number of 2/3/2020.
        (Equal, ((date, en), &["2/3/2020"]), (number, "737458"), &[]),
        // Several lines.
        (
            NotEqual,
            ((text, en), &["1", "2", "2\r3", "3"]),
            (text, "1\r2"),
            &[3],
        ),
        (NotEqual, ((text, en), &["1", "", "3"]), (text, "\r"), &[]),
        (NotEqual, ((text, en), &["1", "", "3"]), (text, "1"), &[2]),
        (
            Less,
            ((number, en), &["3", "12", "25"]),
            (number, "20"),
            &[0, 1],
        ),
        // The index language.
        (
            Equal,
            ((text, Language::French), &accents),
            (text, "élève"),
            &[0, 1, 2, 3],
        ),
        (
            Equal,
            ((text, Language::Default), &accents),
            (text, "élève"),
            &[2, 3],
        ),
        (
            Equal,
            ((text, Language::Unicode), &accents),
            (text, "élève"),
            &[3],
        ),
        (
            Equal,
            ((text, Language::Unicode), &["aB3", "Ab3"]),
            (text, "aB3"),
            &[0],
        ),
        (
            Less,
            ((text, Language::Unicode), &["Z", "b"]),
            (text, "a"),
            &[0],
        ),
        (
            Less,
            ((text, Language::French), &["Z", "b"]),
            (text, "c"),
            &[1],
        ),
        (
            GreaterOrEqual,
            ((text, Language::French), &["e", "é"]),
            (text, "É"),
            &[0, 1],
        ),
        // Letters the tables do not cover, and characters of no key.
        (
            Equal,
            ((text, en), &["\u{20000}", "\u{20001}"]),
            (text, "\u{20001}"),
            &[1],
        ),
        (Equal, ((text, en), &["\u{200D}"]), (text, "\u{200D}"), &[]),
    ];
    for (i, (op, target, (ty, key), want)) in rows.into_iter().enumerate() {
        // This side's own language plays no part.
        let db = matched(op, target, ((ty, Language::Unicode), &[key]));
        for _ in 0..3 {
            assert_eq!(db.related(T, 0, PETS), want, "row {i}");
        }
    }
}

/// Every operator, type and language: the first lookup, those through the
/// index, many records followed at once and the lookups after a write all
/// give the same records.
#[test]
fn every_way_to_follow_a_relationship_agrees() {
    use JoinOp::*;
    let mut dice = Dice(11);
    let kinds = [
        (1, Language::French),
        (1, Language::Unicode),
        (1, Language::Default),
        (2, Language::English),
        (3, Language::English),
        (4, Language::English),
    ];
    let texts = [
        "Élève",
        "eleve",
        "élève",
        "b\rE",
        "1",
        "\u{200D}",
        "\u{20000}",
    ];
    let mut found = 0;
    for (target, current) in (kinds.iter()).flat_map(|t| kinds.map(|c| (*t, c))) {
        for op in [Equal, NotEqual, Less, LessOrEqual, Greater, GreaterOrEqual] {
            let mut of = |ty| {
                let mut all = values(ty, false);
                all.extend(["abc", "2.5\rx"]);
                if ty == 1 {
                    all.extend(texts);
                }
                (0..14).map(|_| dice.pick(&all)).collect::<Vec<_>>()
            };
            let (theirs, ours) = (of(target.0), of(current.0));
            let mut db = matched(op, (target, &theirs), (current, &ours));
            for step in 0..3 {
                let mut each = std::collections::BTreeSet::new();
                for (r, value) in ours.iter().enumerate() {
                    // A copy has no index: its first lookup reads them all.
                    let scan = db.clone().related(T, r, PETS);
                    db.related(T, r, PETS);
                    let what = format!("{target:?} {op:?} {current:?} {value:?}");
                    assert_eq!(db.related(T, r, PETS), scan, "{what}");
                    found += scan.len();
                    each.extend(scan);
                }
                let all: Vec<usize> = (0..ours.len()).collect();
                let many = db.hop(T, &all, PETS, &db.relationships[0]);
                assert!(many.iter().eq(&each), "{target:?} {op:?} {current:?}");
                db.set_values(PETS, step, &[(1, theirs[step + 5].into())]);
            }
        }
    }
    assert!(found > 1000, "{found}");
}
