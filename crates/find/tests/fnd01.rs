//! FND-01 §3: the 138 vectors of `fnd01.tsv` on the `fnd` file of §3.1,
//! the 34 v1.1 vectors on `fnd2` (§3.2: `fnd` plus records 52-58, from
//! `fnd_data.tsv`) and the 10 v1.2 vectors on `fnd3` (§3.3: `fnd` plus
//! records 52-56, from `fnd3_dates.tsv`), and the 4 v1.3 vectors on
//! `fnd5` (§3.4: a copy of `fnd3` with the same dates). All come from
//! `transcribe.py`.

use fmfind::{FieldType, FindError, Language, MemTable, RecordId, Request, Scope, find};

/// `fnd` (records 1-33), `fnd2` (all of `fnd_data.tsv`) or `fnd3`.
fn table(file: &str) -> MemTable {
    let fnd2 = file == "fnd2";
    let mut t = MemTable::new(fmlocale::fr_fr());
    for (name, ty, lang) in [
        ("t", FieldType::Text, Language::French),
        ("tU", FieldType::Text, Language::Unicode),
        ("tP", FieldType::Text, Language::Default),
        ("n", FieldType::Number, Language::French),
        ("d", FieldType::Date, Language::French),
        ("h", FieldType::Time, Language::French),
        ("ts", FieldType::Timestamp, Language::French),
        ("id", FieldType::Number, Language::French),
    ] {
        t.add_field(name, ty, lang);
    }
    for line in include_str!("fnd_data.tsv").lines().skip(1) {
        let c: Vec<&str> = line.split('\t').collect();
        let id: RecordId = c[0].parse().unwrap_or(0);
        if id > 33 && !fnd2 {
            continue;
        }
        t.add_record(
            id,
            &[
                ("id", c[0]),
                ("t", c[1]),
                ("tU", c[1]),
                ("tP", c[1]),
                ("n", c[2]),
                ("d", c[3]),
                ("h", c[4]),
                ("ts", c[5]),
            ],
        );
    }
    if file == "fnd3" || file == "fnd5" {
        for line in include_str!("fnd3_dates.tsv").lines().skip(1) {
            let (id, d) = line.split_once('\t').unwrap_or_default();
            t.add_record(id.parse().unwrap_or(0), &[("id", id), ("d", d)]);
        }
    }
    t
}

/// `a=x and b=y ‖ omit: c=z`, optionally after `Restrict: ` / `Extend: `.
fn requests(text: &str) -> Vec<Request> {
    text.split(" ‖ ")
        .map(|r| {
            let (omit, r) = match r.strip_prefix("omit: ") {
                Some(r) => (true, r),
                None => (false, r),
            };
            let criteria = r
                .split(" and ")
                .filter_map(|c| c.split_once('='))
                .map(|(f, v)| (f.to_string(), v.to_string()))
                .collect();
            Request { omit, criteria }
        })
        .collect()
}

#[test]
fn fnd01_vectors() {
    let names = ["fnd", "fnd2", "fnd3", "fnd5"];
    let files = names.map(table);
    let today = cal15::cal::serial(2026, 11, 30);
    let mut found = Vec::new();
    let mut sections: Vec<(String, usize, usize)> = Vec::new();
    let mut failures = Vec::new();
    for line in include_str!("fnd01.tsv").lines().skip(1) {
        let c: Vec<&str> = line.split('\t').collect();
        let (id, file, section, req, want, alerts) = (c[0], c[1], c[2], c[3], c[4], c[5]);
        let table = &files[names.iter().position(|f| *f == file).unwrap_or(0)];
        let all = fmfind::Table::records(table);
        let (scope_kind, req) = if let Some(r) = req.strip_prefix("Restrict: ") {
            (1, r)
        } else if let Some(r) = req.strip_prefix("Extend: ") {
            (2, r)
        } else {
            // Each vector starts from Show All, except the chained C lines.
            found = all.clone();
            (0, req)
        };
        let prev = found.clone();
        let scope = match scope_kind {
            1 => Scope::Constrain(&prev),
            2 => Scope::Extend(&prev),
            _ => Scope::New,
        };
        let got = find(table, &requests(req), scope, today);
        let want_ids: Vec<RecordId> = want
            .split_whitespace()
            .filter_map(|s| s.parse().ok())
            .collect();
        let ok = match &got {
            Ok(ids) => {
                found = ids.clone();
                alerts.is_empty() && *ids == want_ids
            }
            Err(e) => {
                let letter = match e {
                    FindError::NoRecords => 'A',
                    FindError::EmptyRequest => 'R',
                    FindError::InvalidDate { .. } => 'V',
                    FindError::InvalidTime { .. } => 'T',
                    FindError::NonConforming { .. } => 'N',
                    _ => '?',
                };
                // The found set stays as it was (Cancel).
                alerts.starts_with(letter) && (want_ids.is_empty() || prev == want_ids)
            }
        };
        if sections.last().is_none_or(|s| s.0 != section) {
            sections.push((section.to_string(), 0, 0));
        }
        if let Some(s) = sections.last_mut() {
            s.1 += 1;
            s.2 += usize::from(ok);
        }
        if !ok {
            failures.push(format!(
                "{id} `{req}`: want {want:?} {alerts:?}, got {got:?}"
            ));
        }
    }
    for (s, n, ok) in &sections {
        println!("{s:45} {ok:3}/{n:3}");
    }
    let total: usize = sections.iter().map(|s| s.1).sum();
    println!("total {}/{total}", total - failures.len());
    assert_eq!(total, 138 + 34 + 10 + 4);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn related_fields_need_a_context() {
    let r = Request {
        omit: false,
        criteria: vec![("other::t".into(), "x".into())],
    };
    assert_eq!(
        find(&table("fnd"), &[r], Scope::New, 1),
        Err(FindError::UnknownField("other::t".into()))
    );
}
