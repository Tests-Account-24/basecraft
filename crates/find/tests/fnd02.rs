//! FND-02 §3: the 67 vectors of `fnd02.tsv` (id, field, criterion, error,
//! found count, ids) on the `f2` file, a copy of FND-01's `fnd` (records
//! 1-33 of `fnd_data.tsv`). The vectors run in order, as one script: a
//! refused criterion (400) keeps the previous found set.

use fmfind::{FieldType, Language, MemTable, RecordId, Request, Scope, find};

fn table() -> MemTable {
    let mut t = MemTable::new(fmlocale::fr_fr());
    for (name, ty) in [
        ("n", FieldType::Number),
        ("d", FieldType::Date),
        ("h", FieldType::Time),
        ("ts", FieldType::Timestamp),
    ] {
        t.add_field(name, ty, Language::French);
    }
    for line in include_str!("fnd_data.tsv").lines().skip(1) {
        let c: Vec<&str> = line.split('\t').collect();
        let id: RecordId = c[0].parse().unwrap_or(0);
        if id <= 33 {
            t.add_record(id, &[("n", c[2]), ("d", c[3]), ("h", c[4]), ("ts", c[5])]);
        }
    }
    t
}

#[test]
fn fnd02_vectors() {
    let t = table();
    let today = cal15::cal::serial(2026, 12, 1);
    let mut found: Vec<RecordId> = Vec::new();
    let mut failures = Vec::new();
    let mut total = 0;
    for line in include_str!("fnd02.tsv").lines() {
        let c: Vec<&str> = line.split('\t').collect();
        let (id, field, crit, err, count) = (c[0], c[1], c[2], c[3], c[4]);
        let want: Vec<RecordId> = c[5]
            .split_whitespace()
            .filter_map(|s| s.parse().ok())
            .collect();
        total += 1;
        let req = Request {
            omit: false,
            criteria: vec![(field.to_string(), crit.to_string())],
        };
        let got = find(&t, &[req], Scope::New, today);
        let code = match &got {
            Ok(ids) => {
                found = ids.clone();
                0
            }
            Err(e) => {
                if !e.keeps_found_set() {
                    found.clear();
                }
                e.code()
            }
        };
        if code.to_string() != err || found.len().to_string() != count || found != want {
            failures.push(format!(
                "{id} {field} `{crit}`: want {err} {want:?}, got {code} {got:?}"
            ));
        }
    }
    println!("FND-02: {}/{total}", total - failures.len());
    assert_eq!(total, 67);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
