//! FND-05 §3: the 34 vectors of `fnd05.tsv` (from `transcribe_fnd05.py`),
//! chained in one window on `fnd5`: the FND-01 data (`fnd_data.tsv`,
//! records 1-33) and records 52-68 with the `t` of `fnd04_fnd3.tsv`.

#![allow(clippy::panic)]

use fmfind::sort::{FoundSet, OmitError, Order, SortKey, SortSpec};
use fmfind::{FieldType, Language, MemTable, RecordId, Request, Scope, Table, find};

fn fnd5() -> MemTable {
    let mut t = MemTable::new(fmlocale::fr_fr());
    t.add_field("t", FieldType::Text, Language::French);
    t.add_field("n", FieldType::Number, Language::French);
    for line in include_str!("fnd_data.tsv").lines().skip(1) {
        let c: Vec<&str> = line.split('\t').collect();
        let id: RecordId = c[0].parse().unwrap_or(0);
        if id <= 33 {
            t.add_record(id, &[("t", c[1]), ("n", c[2])]);
        }
    }
    for line in include_str!("fnd04_fnd3.tsv").lines().skip(1) {
        let (id, v) = line.split_once('\t').unwrap_or((line, ""));
        let id: RecordId = id.parse().unwrap_or(0);
        if id >= 52 {
            t.add_record(id, &[("t", v)]);
        }
    }
    t
}

/// `t:a`, `n:d`, `t:a , -keep`.
fn spec(s: &str) -> SortSpec {
    let mut spec = SortSpec::new(Vec::new());
    for part in s.split(" , ") {
        match part.split_once(':') {
            _ if part == "-keep" => spec.keep_sorted = false,
            Some((f, "a")) => spec.keys.push(SortKey::new(f, Order::Ascending)),
            Some((f, "d")) => spec.keys.push(SortKey::new(f, Order::Descending)),
            _ => panic!("bad sort {part}"),
        }
    }
    spec
}

#[test]
fn fnd05_vectors() {
    let table = fnd5();
    let today = cal15::cal::serial(2026, 11, 30);
    let mut win = FoundSet::new(table.records());
    let mut last_find: Vec<Request> = Vec::new();
    let mut failures = Vec::new();
    let mut n = 0;
    for line in include_str!("fnd05.tsv").lines().skip(1) {
        let c: Vec<&str> = line.split('\t').collect();
        let (id, act, before, max) = (c[0], c[1], c[2], c[3]);
        n += 1;
        if let Ok(b) = before.parse::<RecordId>() {
            let at = win.records.iter().position(|&r| r == b);
            win.goto(at.unwrap_or_else(|| panic!("{id}: no record {b}")) + 1);
        }
        let (verb, arg) = act.split_once(' ').unwrap_or((act, ""));
        let mut problem = None;
        match verb {
            "read" => {}
            "all" => win.show_all(&table),
            "swap" => win.show_omitted(&table),
            "omit" => win.omit(),
            "goto" => win.goto(arg.parse().unwrap_or_else(|_| panic!("bad vector"))),
            "omitn" => {
                let (k, how) = arg.split_once(' ').unwrap_or((arg, ""));
                let k: usize = k.parse().unwrap_or_else(|_| panic!("bad vector"));
                let r = win.omit_multiple(k);
                match (how, r) {
                    ("", r) => problem = r.err().map(|e| format!("{e:?}")),
                    // *Ignorer* again with the corrected value, or *Annuler*.
                    (_, Err(OmitError::OutOfRange { max: m })) => {
                        if !max.is_empty() && max != m.to_string() {
                            problem = Some(format!("max {m}, want {max}"));
                        }
                        if how == "twice" {
                            problem = problem.or(win.omit_multiple(m).err().map(|e| e.to_string()));
                        }
                    }
                    (_, Ok(())) => problem = Some("n was accepted".into()),
                }
            }
            "find" => {
                let (f, v) = arg.split_once('=').unwrap_or_else(|| panic!("bad vector"));
                last_find = vec![Request {
                    omit: false,
                    criteria: vec![(f.into(), v.into())],
                }];
                match find(&table, &last_find, Scope::New, today) {
                    Ok(ids) => win.replace(ids),
                    Err(e) => problem = Some(e.to_string()),
                }
            }
            "refind" => match find(&table, &last_find, Scope::New, today) {
                Ok(ids) => win.replace(ids),
                Err(e) => problem = Some(e.to_string()),
            },
            "sort" => {
                problem = win
                    .sort(&table, &(), spec(arg))
                    .err()
                    .map(|e| e.to_string())
            }
            v => panic!("action {v}"),
        }
        let got = [
            (win.state as u8).to_string(),
            win.record_number().to_string(),
            win.current_record()
                .map(|r| r.to_string())
                .unwrap_or_default(),
            win.records.len().to_string(),
            win.records
                .iter()
                .map(|r| r.to_string())
                .collect::<Vec<_>>()
                .join(" "),
        ];
        // O20a has no reading: the dialog was cancelled, O20b reads.
        let want = &c[4..9];
        let ok = problem.is_none() && (want[0].is_empty() || got[..] == *want);
        if !ok {
            failures.push(format!(
                "{id} `{act}`: want {want:?}\n           got {got:?} {problem:?}"
            ));
        }
    }
    println!(
        "{:40} {:3}/{n:3}",
        "O: found sets (chained)",
        n - failures.len()
    );
    assert_eq!(n, 34);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// The 🔸 cases of §5, as chosen: omitting the last record empties the
/// set; n = 0 is refused; show all from an empty set is on record 1;
/// show omitted only from every record is empty; state 2 is kept by omit.
#[test]
fn uncertain_cases() {
    let table = fnd5();
    let mut win = FoundSet::new(vec![5]);
    win.omit();
    assert_eq!((win.records.len(), win.record_number()), (0, 0));
    win.omit();
    assert_eq!(win.omit_multiple(1), Err(OmitError::OutOfRange { max: 0 }));
    win.show_all(&table);
    assert_eq!((win.record_number(), win.current_record()), (1, Some(1)));
    // FND-05 v1.1 §2.6: 0 omits nothing, no alert; Show Omitted Only with
    // every record found gives an empty found set.
    assert_eq!(win.omit_multiple(0), Ok(()));
    assert_eq!(win.records.len(), 50);
    win.show_omitted(&table);
    assert_eq!((win.records.len(), win.record_number()), (0, 0));
    let mut win = FoundSet::new(table.records());
    win.state = fmfind::sort::SortState::PartlySorted;
    win.omit();
    assert_eq!(win.state, fmfind::sort::SortState::PartlySorted);
}
