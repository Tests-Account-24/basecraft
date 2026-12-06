//! Runs every CAL-17 §3 vector of `cal17.tsv` (made by `extract_cal17.py`
//! from the spec) and prints a per-function summary.
//!
//! - Series 1 (locales `fr`, `en`): evaluated as by `Evaluate`, the visible
//!   text and `EvaluationError` compared; `fail` is a failure of the whole
//!   expression.
//! - Series 2 (locale `s17`): the file `s17` of §3 *Method*, modelled by
//!   [`S17`], evaluated from `cal03_test` record 1. A `fail` is checked on
//!   the Data Viewer display.
//! - GetSummary (locales `s17g`, `s17gs`): `s17` with the summary fields
//!   `sT` = Total, `sAvg` = Average and `sCount` = Count of `id1`,
//!   unsorted and sorted by `kx`; v1.2 `s17g:a,kx` is sorted by `a`, then
//!   `kx`.

use cal01::{Context, LocaleElements, MemoryContext, UNCATCHABLE, Value, data_viewer, evaluate};
use std::collections::{BTreeMap, HashMap};

fn same(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

#[derive(Clone, Copy)]
enum Op {
    Eq,
    Ne,
    Lt,
    Cross,
}

/// A relationship `parent::pkey op child::ckey`, sorted ascending by `sort`.
struct Rel {
    parent: &'static str,
    pkey: &'static str,
    op: Op,
    child: &'static str,
    ckey: &'static str,
    sort: Option<&'static str>,
}

type Record = HashMap<String, Vec<Value>>;

/// The `s17` file: `cal03_test` (records 1–3) and `rel` (SCH-04 §3.1),
/// the occurrences the vectors use, and the found set of `cal03_test`.
/// Dates are stored as `yyyymmdd` numbers: they only serve as keys.
struct S17 {
    /// `(occurrence, base table)`; the first is the context.
    occurrences: Vec<(&'static str, &'static str)>,
    fields: HashMap<&'static str, Vec<&'static str>>,
    records: HashMap<&'static str, Vec<Record>>,
    rels: Vec<Rel>,
    found: Vec<usize>,
    /// The fields the found set is sorted by.
    sort: Vec<&'static str>,
    current: usize,
    vars: HashMap<(String, i64), Value>,
}

fn num(t: &str) -> Value {
    let mut ctx = MemoryContext::default();
    evaluate(t, fmlocale::en_us(), &mut ctx)
        .result
        .unwrap_or_else(|_| Value::empty())
}

fn record(fields: &[&str], row: &[&[&str]]) -> Record {
    fields
        .iter()
        .zip(row)
        .map(|(f, reps)| {
            let reps = reps
                .iter()
                .map(|t| if t.is_empty() { Value::empty() } else { num(t) })
                .collect();
            (f.to_lowercase(), reps)
        })
        .collect()
}

impl S17 {
    fn new() -> Self {
        // The summaries of `id1` (no stored value): Total, Average, Count.
        let cal03 = ["id1", "a", "kx", "d1", "r", "sT", "sAvg", "sCount"];
        let rel = ["id2", "k", "v", "ve", "cmap", "d2"];
        let cal03_rows: [[&[&str]; 5]; 3] = [
            [&["1"], &["100"], &["100"], &["20200115"], &["4", "5"]],
            [&["2"], &["100"], &["50"], &["20200115"], &[""]],
            [&["3"], &["100"], &["500"], &["20200115"], &[""]],
        ];
        let rel_rows: [[&[&str]; 6]; 3] = [
            [&["1"], &["7"], &["20"], &["1"], &["3"], &["20200201"]],
            [&["2"], &["7"], &["5"], &[""], &["1"], &["20200120"]],
            [&["3"], &["100"], &["1"], &["3"], &["2"], &["20200110"]],
        ];
        let rel_of = |parent, pkey, op, child, ckey, sort| Rel {
            parent,
            pkey,
            op,
            child,
            ckey,
            sort,
        };
        S17 {
            occurrences: vec![
                ("cal03_test", "cal03_test"),
                ("rel", "rel"),
                ("Rl", "rel"),
                ("Rs", "rel"),
                ("Bx", "rel"),
                ("Cx", "cal03_test"),
                ("Rd", "rel"),
            ],
            fields: HashMap::from([("cal03_test", cal03.to_vec()), ("rel", rel.to_vec())]),
            records: HashMap::from([
                (
                    "cal03_test",
                    cal03_rows.iter().map(|r| record(&cal03, r)).collect(),
                ),
                ("rel", rel_rows.iter().map(|r| record(&rel, r)).collect()),
            ]),
            rels: vec![
                rel_of("cal03_test", "a", Op::Eq, "rel", "k", None),
                rel_of("cal03_test", "kx", Op::Eq, "Rl", "k", None),
                rel_of("cal03_test", "a", Op::Cross, "Rs", "k", Some("ve")),
                rel_of("cal03_test", "a", Op::Ne, "Bx", "k", None),
                rel_of("Bx", "cmap", Op::Eq, "Cx", "id1", None),
                rel_of("cal03_test", "d1", Op::Lt, "Rd", "d2", None),
            ],
            found: vec![0, 1, 2],
            sort: Vec::new(),
            current: 0,
            vars: HashMap::new(),
        }
    }

    fn base(&self, occ: &str) -> Option<&'static str> {
        self.occurrences
            .iter()
            .find(|(o, _)| same(o, occ))
            .map(|(_, b)| *b)
    }

    fn is_context(&self, occ: &str) -> bool {
        same(occ, self.occurrences[0].0)
    }

    fn value(&self, base: &str, i: usize, field: &str, rep: i64) -> Value {
        let reps = self.records[base][i].get(&field.trim().to_lowercase());
        usize::try_from(rep - 1)
            .ok()
            .and_then(|r| reps?.get(r).cloned())
            .unwrap_or_else(Value::empty)
    }

    /// A key as a number; `None` when empty.
    fn key(&self, base: &str, i: usize, field: &str) -> Option<f64> {
        self.value(base, i, field, 1)
            .to_text(fmlocale::en_us())
            .parse()
            .ok()
    }

    /// The records of `occ`'s set (SCH-04 §2.4): matching records in
    /// creation order, each once (the union over a parent set), then the
    /// relationship's stable sort, empty values first.
    fn set(&self, occ: &str) -> Vec<usize> {
        if self.is_context(occ) {
            return vec![self.current];
        }
        let Some(rel) = self.rels.iter().find(|r| same(r.child, occ)) else {
            return Vec::new();
        };
        let (Some(pb), Some(cb)) = (self.base(rel.parent), self.base(occ)) else {
            return Vec::new();
        };
        let parents = self.set(rel.parent);
        let hit = |i: usize, j: usize| {
            let (p, c) = (self.key(pb, i, rel.pkey), self.key(cb, j, rel.ckey));
            match (rel.op, p, c) {
                (_, None, _) => false,
                (Op::Cross, ..) => true,
                (_, _, None) => false,
                (Op::Eq, Some(p), Some(c)) => p == c,
                (Op::Ne, Some(p), Some(c)) => p != c,
                (Op::Lt, Some(p), Some(c)) => p < c,
            }
        };
        let mut out: Vec<usize> = (0..self.records[cb].len())
            .filter(|&j| parents.iter().any(|&i| hit(i, j)))
            .collect();
        if let Some(s) = rel.sort {
            out.sort_by(|&a, &b| {
                self.key(cb, a, s)
                    .partial_cmp(&self.key(cb, b, s))
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
        }
        out
    }

    /// `s17g` sorted ascending by `keys` (numbers), e.g. by `kx`: records
    /// 2, 1, 3 (`kx` 50, 100, 500).
    fn sorted_by(keys: Vec<&'static str>) -> Self {
        let mut s = S17::new();
        let k = |i: usize| -> Vec<Option<f64>> {
            keys.iter().map(|f| s.key("cal03_test", i, f)).collect()
        };
        let mut found = s.found.clone();
        found.sort_by(|&a, &b| k(a).partial_cmp(&k(b)).unwrap_or(std::cmp::Ordering::Equal));
        s.found = found;
        s.sort = keys;
        s
    }

    /// The occurrence and base of a field reference; 106 / 102 when unknown.
    fn resolve(&self, table: Option<&str>, name: &str) -> Result<(String, &'static str), u32> {
        let occ = table.unwrap_or(self.occurrences[0].0).trim();
        let base = self.base(occ).ok_or(106u32)?;
        if !self.fields[base].iter().any(|f| same(f, name)) {
            return Err(102);
        }
        Ok((occ.to_string(), base))
    }
}

impl Context for S17 {
    fn field(&self, table: Option<&str>, name: &str) -> Result<Value, u32> {
        self.field_rep(table, name, 1)
    }
    fn field_rep(&self, table: Option<&str>, name: &str, rep: i64) -> Result<Value, u32> {
        if self.is_summary(table, name) {
            let all: Vec<usize> = (1..=self.found.len()).collect();
            return self.summary(table, name, &all);
        }
        let (occ, base) = self.resolve(table, name)?;
        Ok(match self.set(&occ).first() {
            Some(&i) => self.value(base, i, name, rep),
            None => Value::empty(),
        })
    }
    fn variable(&self, name: &str, rep: i64) -> Value {
        self.vars
            .get(&(name.to_lowercase(), rep))
            .cloned()
            .unwrap_or_else(Value::empty)
    }
    fn set_variable(&mut self, name: &str, rep: i64, value: Value) {
        self.vars.insert((name.to_lowercase(), rep), value);
    }
    fn get(&self, param: &str) -> Value {
        if same(param, "SortState") {
            num(if self.sort.is_empty() { "0" } else { "1" })
        } else {
            Value::empty()
        }
    }
    fn current_year(&self) -> i32 {
        2026
    }
    fn is_related(&self, table: &str) -> bool {
        self.base(table).is_some() && !self.is_context(table)
    }
    fn record_count(&self, table: Option<&str>) -> Result<usize, u32> {
        let occ = table.unwrap_or(self.occurrences[0].0);
        self.base(occ).ok_or(106u32)?;
        Ok(if self.is_context(occ) {
            self.found.len()
        } else {
            self.set(occ).len()
        })
    }
    fn record_field(
        &self,
        table: Option<&str>,
        name: &str,
        n: usize,
        rep: i64,
    ) -> Result<Value, u32> {
        let (occ, base) = self.resolve(table, name)?;
        let set = if self.is_context(&occ) {
            self.found.clone()
        } else {
            self.set(&occ)
        };
        Ok(set
            .get(n - 1)
            .map_or_else(Value::empty, |&i| self.value(base, i, name, rep)))
    }
    fn is_summary(&self, table: Option<&str>, name: &str) -> bool {
        self.resolve(table, name).is_ok_and(|(_, base)| {
            base == "cal03_test" && ["sT", "sAvg", "sCount"].iter().any(|s| same(name, s))
        })
    }
    fn sort_fields(&self) -> Vec<String> {
        self.sort.iter().map(|f| f.to_string()).collect()
    }
    /// Total, Average or Count of `id1` over those found-set records.
    fn summary(&self, _table: Option<&str>, name: &str, records: &[usize]) -> Result<Value, u32> {
        let ids: Vec<f64> = records
            .iter()
            .filter_map(|&n| self.key("cal03_test", self.found[n - 1], "id1"))
            .collect();
        let total: f64 = ids.iter().sum();
        let out = if same(name, "sCount") {
            ids.len() as f64
        } else if same(name, "sAvg") {
            total / ids.len() as f64
        } else {
            total
        };
        Ok(num(&out.to_string()))
    }
    fn lookup_next(&self, table: &str, name: &str, higher: bool) -> Result<Value, u32> {
        let (_, cb) = self.resolve(Some(table), name)?;
        let rel = self
            .rels
            .iter()
            .find(|r| same(r.child, table))
            .ok_or(106u32)?;
        let pb = self.base(rel.parent).ok_or(106u32)?;
        let Some(cur) = self.key(pb, self.current, rel.pkey) else {
            return Ok(Value::empty());
        };
        let keys: Vec<Option<f64>> = (0..self.records[cb].len())
            .map(|j| self.key(cb, j, rel.ckey))
            .collect();
        let near = keys
            .iter()
            .flatten()
            .filter(|&&k| if higher { k > cur } else { k < cur })
            .copied()
            .reduce(|a, b| if higher { a.min(b) } else { a.max(b) });
        // v1.5 (LK15): no lower or higher key is `?` with 401.
        near
            .and_then(|k| keys.iter().position(|&x| x == Some(k)))
            .map(|j| self.value(cb, j, name, 1))
            .ok_or(401)
    }
}

/// The unstored calculations of LK01. 🔸 Their formulas are not given by
/// the spec; these are the ones the names and results imply.
const LK01_COLUMNS: &[&str] = &[
    "id1",
    "kx",
    "Lookup(Rl::v; \"none\")",
    "Lookup(Rl::v)",
    "LookupNext(Rl::v; Lower)",
    "LookupNext(Rl::v; Higher)",
    "GetNthRecord(Rl::v; 2)",
    "GetField(\"Rl::v\")",
    "Self & \"|\"",
    "Lookup(Rs::v)",
    "Lookup(Bx::v)",
];

/// LK01: `ExecuteSQL` reads every record; an error reads as empty.
fn lk01() -> String {
    let loc = fmlocale::fr_fr();
    let mut ctx = S17::new();
    let mut rows = Vec::new();
    for i in ctx.found.clone() {
        ctx.current = i;
        let cols: Vec<String> = LK01_COLUMNS
            .iter()
            .map(|c| {
                let out = evaluate(c, loc, &mut ctx);
                out.result.map_or(String::new(), |v| v.to_text(loc))
            })
            .collect();
        rows.push(cols.join(","));
    }
    rows.join("/")
}

fn series1(locale: &str) -> (&'static LocaleElements, MemoryContext) {
    let loc = if locale == "fr" {
        fmlocale::fr_fr()
    } else {
        fmlocale::en_us()
    };
    let table = if locale == "fr" {
        "cal15_test"
    } else {
        "cal15_enus"
    };
    let ctx = MemoryContext {
        table: table.into(),
        fields: vec![(table.into(), "Clé primaire".into(), Value::Text("x".into()))],
        current_year: 2026,
        ..MemoryContext::default()
    };
    (loc, ctx)
}

fn check(id: &str, locale: &'static str, src: &str, text: &str, error: &str) -> Result<(), String> {
    if id == "LK01" {
        let got = lk01();
        return (got == text).then_some(()).ok_or(format!("got {got:?}"));
    }
    let (loc, got) = if locale.starts_with("s17g") {
        let mut ctx = match locale.split_once(':') {
            _ if locale == "s17gs" => S17::sorted_by(vec!["kx"]),
            Some((_, keys)) => S17::sorted_by(keys.split(',').collect()),
            None => S17::new(),
        };
        let loc = fmlocale::fr_fr();
        (loc, evaluate(src, loc, &mut ctx))
    } else if locale == "s17" {
        let loc = fmlocale::fr_fr();
        if error == "fail" {
            let shown = data_viewer(src, loc, &mut S17::new());
            return (shown == text)
                .then_some(())
                .ok_or(format!("got {shown:?}"));
        }
        (loc, evaluate(src, loc, &mut S17::new()))
    } else {
        let (loc, mut ctx) = series1(locale);
        (loc, evaluate(src, loc, &mut ctx))
    };
    let got = match (&got.result, got.error) {
        (Err(_), UNCATCHABLE) => ("?".to_string(), "fail".to_string()),
        (_, e) => (got.text(loc).replace('\r', "¶"), e.to_string()),
    };
    if got.0 == text && got.1 == error {
        Ok(())
    } else {
        Err(format!("got {got:?}"))
    }
}

fn run() {
    let tsv = include_str!("cal17.tsv");
    let mut summary: BTreeMap<&str, [u32; 2]> = BTreeMap::new();
    let mut failures = Vec::new();
    for line in tsv.lines().skip(1) {
        let f: Vec<&str> = line.split('\t').collect();
        let entry = summary.entry(f[0]).or_default();
        match check(f[1], f[2], f[3], f[4], f[5]) {
            Ok(()) => entry[0] += 1,
            Err(why) => {
                entry[1] += 1;
                failures.push(format!(
                    "{} {} {:?}: expected {:?} err {}, {why}",
                    f[1], f[2], f[3], f[4], f[5]
                ));
            }
        }
    }
    println!("CAL-17 vectors, fr-FR, en-US, s17 and s17g (function: passed / failed)");
    for (g, [p, fl]) in &summary {
        println!("  {g}: {p} / {fl}");
    }
    for f in &failures {
        println!("FAIL {f}");
    }
    assert!(failures.is_empty(), "{} vectors failed", failures.len());
}

#[test]
fn cal17_vectors() {
    // 300 nested `Evaluate`s (SR12) need a large stack in a debug build.
    std::thread::Builder::new()
        .stack_size(64 << 20)
        .spawn(run)
        .unwrap()
        .join()
        .unwrap();
}
