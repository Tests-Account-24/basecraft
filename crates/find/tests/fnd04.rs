//! FND-04 §3: the 73 vectors of `fnd04.tsv` (from `transcribe_fnd04.py`)
//! on the `srt` file: the FND-01 data (`fnd_data.tsv`, records 1-33) plus
//! `k` = `Mod ( id ; 3 )`, `rp` (repetition 1 = `100 - id`), the summary
//! `sN` = Total of `n`, and the occurrences `R` and `Rs` related by
//! `k = k` (`Rs` sorted by `rp` ascending).

#![allow(clippy::panic)]

use cal02::Number;
use fmfind::sort::{FoundSet, Order, SortContext, SortKey, SortSpec};
use fmfind::{FieldType, Language, MemTable, RecordId, Request, Scope, Table, find};

/// The value lists of §3.
fn list(name: &str) -> Vec<String> {
    let items: &[&str] = match name {
        "vl" => &["Marie", "jean", "x", "-", "10", "zzz", "abc123"],
        "vn" => &["10", "1,5", "-3", "abc"],
        "vl2" => &["x", "Marie", "10", "Eleve", "strasse"],
        _ => panic!("no value list {name}"),
    };
    items.iter().map(|s| s.to_string()).collect()
}

fn add(t: &mut MemTable, id: RecordId, values: &[(&str, &str)]) {
    let (sid, k, rp) = (
        id.to_string(),
        (id % 3).to_string(),
        (100 - id as i64).to_string(),
    );
    let mut v = vec![("id", sid.as_str()), ("k", k.as_str()), ("rp", rp.as_str())];
    v.extend_from_slice(values);
    t.add_record(id, &v);
}

fn srt() -> MemTable {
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
        ("k", FieldType::Number, Language::French),
        ("rp", FieldType::Number, Language::French),
    ] {
        t.add_field(name, ty, lang);
    }
    for line in include_str!("fnd_data.tsv").lines().skip(1) {
        let c: Vec<&str> = line.split('\t').collect();
        let id: RecordId = c[0].parse().unwrap_or(0);
        if id > 33 {
            continue;
        }
        let v = [
            ("t", c[1]),
            ("tU", c[1]),
            ("tP", c[1]),
            ("n", c[2]),
            ("d", c[3]),
            ("h", c[4]),
            ("ts", c[5]),
        ];
        add(&mut t, id, &v);
    }
    t
}

struct Srt<'a>(&'a MemTable);

impl SortContext for Srt<'_> {
    fn related_field(&self, occurrence: &str, field: &str) -> Option<(FieldType, Language)> {
        matches!(occurrence, "R" | "Rs").then(|| self.0.field(field))?
    }
    /// `R`: the first record with the same `k` in creation order. `Rs`:
    /// sorted by `rp` (`100 - id`) ascending, so the highest id.
    fn related_value(&self, record: RecordId, occurrence: &str, field: &str) -> Option<String> {
        let mut same = self.0.records().into_iter().filter(|r| r % 3 == record % 3);
        let first = match occurrence {
            "R" => same.next(),
            "Rs" => same.max(),
            _ => None,
        }?;
        Some(self.0.value(first, field))
    }
    /// `sN` = Total of `n`: the sum of the valid numbers.
    fn summary(&self, field: &str, records: &[RecordId]) -> Option<Number> {
        assert_eq!(field, "sN");
        let loc = cal02::Locale {
            decimal: ',',
            month_first: false,
        };
        records
            .iter()
            .filter_map(|&r| cal02::text_to_number(&self.0.value(r, "n"), &loc).ok()?)
            .try_fold(Number::zero(), |a, n| a.add(&n).ok())
    }
}

/// `t:a`, `R::t:a`, `t:v=vl`, `t:a:L=Unicode`, `k:a:S=sN`, `t:a:N`. A
/// new key starts with the summary and language of the key before (the
/// dialog copies them, §2.1; S41, S44).
fn key(s: &str, before: Option<&SortKey>) -> SortKey {
    let (field, opts) = match s.split_once("::") {
        Some((occ, rest)) => {
            let (f, o) = rest.split_once(':').unwrap_or_else(|| panic!("bad vector"));
            (format!("{occ}::{f}"), o)
        }
        None => {
            let (f, o) = s.split_once(':').unwrap_or_else(|| panic!("bad vector"));
            (f.to_string(), o)
        }
    };
    let mut k = SortKey::new(&field, Order::Ascending);
    if let Some(b) = before {
        k.language = b.language;
        k.regroup = b.regroup.clone();
    }
    for o in opts.split(':') {
        match o {
            "a" => k.order = Order::Ascending,
            "d" => k.order = Order::Descending,
            "N" => k.regroup = None,
            o if o.starts_with("v=") => k.order = Order::ValueList(list(&o[2..])),
            o if o.starts_with("L=") => {
                k.language =
                    Some(Language::from_menu_name(&o[2..]).unwrap_or_else(|| panic!("{o}")));
            }
            o if o.starts_with("S=") => k.regroup = Some(o[2..].to_string()),
            o => panic!("option {o}"),
        }
    }
    k
}

fn spec(s: &str) -> SortSpec {
    let mut spec = SortSpec::new(Vec::new());
    for part in s.split(" , ") {
        match part {
            "+blank" => spec.blanks_last = true,
            "-keep" => spec.keep_sorted = false,
            k => spec.keys.push(key(k, spec.keys.last())),
        }
    }
    spec
}

#[test]
fn fnd04_vectors() {
    let mut table = srt();
    let mut win = FoundSet::new(table.records());
    // The window state saved with the file, and whether the session wrote
    // to the file (§2.8: the state is saved only then).
    let mut saved = win.clone();
    let mut modified = false;
    let mut next_id: RecordId = 52;
    let today = cal15::cal::serial(2026, 11, 30);
    let mut sections: Vec<(char, usize, usize)> = Vec::new();
    let mut failures = Vec::new();
    for line in include_str!("fnd04.tsv").lines().skip(1) {
        let c: Vec<&str> = line.split('\t').collect();
        let (id, reopen, op, state, want) = (c[0], c[1] == "1", c[2], c[3], c[4]);
        if id.starts_with('A') {
            continue; // v1.1, on `fnd3`: fnd04_v11_vectors
        }
        if reopen {
            if modified {
                saved = win.clone();
            }
            win = saved.clone();
            modified = false;
        }
        let (verb, arg) = op.split_once(' ').unwrap_or((op, ""));
        let r = match verb {
            "probe" => Ok(()),
            "sort" => win.sort(&table, &Srt(&table), spec(arg)),
            "unsort" => {
                win.unsort(&table);
                Ok(())
            }
            "goto" => {
                win.goto(arg.parse().ok().unwrap_or_else(|| panic!("bad vector")));
                Ok(())
            }
            "set" => {
                let (f, v) = arg.split_once('=').unwrap_or_else(|| panic!("bad vector"));
                table.set(
                    win.current_record().unwrap_or_else(|| panic!("bad vector")),
                    f,
                    v,
                );
                modified = true;
                win.changed(&table, &Srt(&table))
            }
            "new" => {
                let (f, v) = arg.split_once('=').unwrap_or_else(|| panic!("bad vector"));
                add(&mut table, next_id, &[(f, v)]);
                modified = true;
                next_id += 1;
                win.created(&table, &Srt(&table), next_id - 1)
            }
            "find" => {
                let (f, v) = arg.split_once('=').unwrap_or_else(|| panic!("bad vector"));
                let r = Request {
                    omit: false,
                    criteria: vec![(f.into(), v.into())],
                };
                win.replace(
                    find(&table, &[r], Scope::New, today)
                        .ok()
                        .unwrap_or_else(|| panic!("bad vector")),
                );
                Ok(())
            }
            "all" => {
                win.replace(table.records());
                Ok(())
            }
            v => panic!("operation {v}"),
        };
        let got: Vec<String> = win.records.iter().map(|r| r.to_string()).collect();
        let got_state = (win.state as u8).to_string();
        let ok = r.is_ok() && got.join(" ") == want && got_state == state;
        let sec = id.chars().next().unwrap_or_else(|| panic!("bad vector"));
        if sections.last().is_none_or(|s| s.0 != sec) {
            sections.push((sec, 0, 0));
        }
        if let Some(s) = sections.last_mut() {
            s.1 += 1;
            s.2 += usize::from(ok);
        }
        if !ok {
            failures.push(format!(
                "{id} `{op}`: want {state} {want}\n            got {got_state} {} {r:?}",
                got.join(" ")
            ));
        }
    }
    // Merge the interleaved S lines into one summary per letter.
    let mut summary: Vec<(char, usize, usize)> = Vec::new();
    for (s, n, ok) in sections {
        match summary.iter_mut().find(|x| x.0 == s) {
            Some(x) => {
                x.1 += n;
                x.2 += ok;
            }
            None => summary.push((s, n, ok)),
        }
    }
    for (s, n, ok) in &summary {
        let name = match s {
            'U' => "U: unsorted probe",
            'S' => "S: sorts (§2.2-§2.7)",
            'M' => "M: keep sorted order, finds (§2.8)",
            'R' => "R: reopening (§2.8)",
            _ => "?",
        };
        println!("{name:40} {ok:3}/{n:3}");
    }
    let total: usize = summary.iter().map(|s| s.1).sum();
    println!("total {}/{total}", total - failures.len());
    assert_eq!(total, 73);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// The v1.1 vectors A18-A20 (§3), on `fnd3`: the found set of
/// `fnd04_fnd3.tsv` (records 15 and 16 of `fnd`, and 52-68 with their `t`).
#[test]
fn fnd04_v11_vectors() {
    let mut table = srt();
    let mut found = Vec::new();
    for line in include_str!("fnd04_fnd3.tsv").lines().skip(1) {
        let (id, t) = line.split_once('\t').unwrap_or((line, ""));
        let id: RecordId = id.parse().unwrap_or_else(|_| panic!("bad record"));
        if id > 33 {
            add(&mut table, id, &[("t", t), ("tU", t), ("tP", t)]);
        }
        found.push(id);
    }
    let mut failures = Vec::new();
    let mut n = 0;
    for line in include_str!("fnd04.tsv").lines().skip(1) {
        let c: Vec<&str> = line.split('\t').collect();
        let (id, op, want) = (c[0], c[2], c[4]);
        if !id.starts_with('A') {
            continue;
        }
        n += 1;
        let arg = op
            .strip_prefix("sort ")
            .unwrap_or_else(|| panic!("bad vector"));
        let mut win = FoundSet::new(found.clone());
        let r = win.sort(&table, &Srt(&table), spec(arg));
        let got: Vec<String> = win.records.iter().map(|r| r.to_string()).collect();
        if r.is_err() || got.join(" ") != want {
            failures.push(format!(
                "{id} `{op}`: want {want}\n    got {}",
                got.join(" ")
            ));
        }
    }
    println!(
        "{:40} {:3}/{n:3}",
        "A: punctuation inside text (v1.1)",
        n - failures.len()
    );
    assert_eq!(n, 3);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// §2.9.1, V1203–V1205: the list `vl` = `b`, `c`, `a` over the values
/// `b`, `a`, `y`, `c`, empty and `x`; direction `00` and `02` give the
/// list order, `01` its exact reverse.
#[test]
fn fnd04_v12_value_list_direction() {
    let mut t = MemTable::new(fmlocale::fr_fr());
    t.add_field("t", FieldType::Text, Language::French);
    for (id, v) in [(1, "b"), (2, "a"), (3, "y"), (4, "c"), (5, ""), (6, "x")] {
        t.add_record(id, &[("t", v)]);
    }
    let vl: Vec<String> = ["b", "c", "a"].iter().map(|s| s.to_string()).collect();
    let order = |o: Order| {
        let mut win = FoundSet::new((1..=6).collect());
        let r = win.sort(&t, &Srt(&t), SortSpec::new(vec![SortKey::new("t", o)]));
        assert!(r.is_ok());
        win.records
            .iter()
            .map(|&r| t.value(r, "t"))
            .collect::<Vec<_>>()
            .join(",")
    };
    assert_eq!(order(Order::ValueList(vl.clone())), "b,c,a,,x,y");
    assert_eq!(order(Order::ReversedValueList(vl)), "y,x,,a,c,b");
}
