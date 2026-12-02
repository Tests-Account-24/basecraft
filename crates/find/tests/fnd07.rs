//! FND-07 §3: the 24 Quick Find terms Q01-Q24 and the chain S01 on `qf`
//! (the analyst's `fnd3` with records 52-68: FND-01 §3.1 data, `g` =
//! `Div ( id ; 10 )`, the occurrence `C` related by `id = C::g`, the
//! unstored `u`, `un`, `uR`, `uS` of FND-03; `t` of 52-68 from
//! `fnd04_fnd3.tsv`, `d` of 52-56 from `fnd3_dates.tsv`).
//!
//! The layout `fnd` has 13 quick-find fields; which ones is not given, so
//! they are taken as `t n d h ts id g u un uR uS C::t C::n` (choice).
//! Before each term every record is shown; the found set is checked to
//! stay unchanged on 400 and 401. Run with `--nocapture` for the summary.

#![allow(clippy::panic)]

use cal02::Number;
use fmfind::{FieldType, FindContext, FindError, Language, MemTable, RecordId, Table, quick_find};
use fmlocale::LocaleElements;

struct Fnd3 {
    base: MemTable,
    num: cal02::Locale,
}

impl Fnd3 {
    /// `fnd3`, or `fnd5` with records 52-68.
    fn new(fnd5: bool) -> Self {
        let mut base = MemTable::new(fmlocale::fr_fr());
        for (name, ty) in [
            ("t", FieldType::Text),
            ("n", FieldType::Number),
            ("d", FieldType::Date),
            ("h", FieldType::Time),
            ("ts", FieldType::Timestamp),
            ("id", FieldType::Number),
            ("g", FieldType::Number),
        ] {
            base.add_field(name, ty, Language::French);
        }
        for line in include_str!("fnd_data.tsv").lines().skip(1) {
            let c: Vec<&str> = line.split('\t').collect();
            let id: RecordId = c[0].parse().unwrap_or_else(|_| panic!("bad record"));
            if id > 33 {
                continue;
            }
            let g = (id / 10).to_string();
            base.add_record(
                id,
                &[
                    ("id", c[0]),
                    ("g", &g),
                    ("t", c[1]),
                    ("n", c[2]),
                    ("d", c[3]),
                    ("h", c[4]),
                    ("ts", c[5]),
                ],
            );
        }
        if fnd5 {
            let dates = include_str!("fnd3_dates.tsv");
            for line in include_str!("fnd04_fnd3.tsv").lines().skip(1) {
                let (id, t) = line.split_once('\t').unwrap_or((line, ""));
                let n: RecordId = id.parse().unwrap_or_else(|_| panic!("bad record"));
                if n < 52 {
                    continue;
                }
                let d = dates
                    .lines()
                    .find_map(|l| l.strip_prefix(&format!("{id}\t")))
                    .unwrap_or("");
                let g = (n / 10).to_string();
                base.add_record(n, &[("id", id), ("g", &g), ("t", t), ("d", d)]);
            }
        }
        Fnd3 {
            base,
            num: cal02::Locale {
                decimal: ',',
                month_first: false,
            },
        }
    }

    fn number(&self, id: RecordId, field: &str) -> Option<Number> {
        cal02::text_to_number(&self.base.value(id, field), &self.num)
            .ok()
            .flatten()
    }

    fn children(&self, parent: RecordId) -> Vec<RecordId> {
        let p = parent.to_string();
        self.base
            .records()
            .into_iter()
            .filter(|&r| self.base.value(r, "g") == p)
            .collect()
    }
}

/// The unstored calculations, evaluated per record.
impl Table for Fnd3 {
    fn records(&self) -> Vec<RecordId> {
        self.base.records()
    }
    fn field(&self, name: &str) -> Option<(FieldType, Language)> {
        match name {
            "u" => Some((FieldType::Text, Language::French)),
            "un" | "uR" | "uS" => Some((FieldType::Number, Language::French)),
            f => self.base.field(f),
        }
    }
    fn value(&self, id: RecordId, field: &str) -> String {
        let text = |n: Option<Number>| n.map(|n| n.to_text(&self.num)).unwrap_or_default();
        match field {
            "u" => self.base.value(id, "t"),
            // ponytail: `abc * 2` is taken as empty; any valid number would
            // do, `un = ?` only needs it not to be an invalid value (U11).
            "un" => text(
                self.number(id, "n")
                    .and_then(|n| n.mul(&Number::from_i64(2)).ok()),
            ),
            // Empty without related records: « Ne pas évaluer si toutes les
            // rubriques référencées sont vides » (U09, U16).
            "uR" => match self.children(id).len() {
                0 => String::new(),
                n => n.to_string(),
            },
            "uS" => {
                let kids = self.children(id);
                if kids.is_empty() {
                    return String::new();
                }
                text(
                    kids.iter()
                        .filter_map(|&c| self.number(c, "n"))
                        .try_fold(Number::zero(), |a, n| a.add(&n).ok()),
                )
            }
            f => self.base.value(id, f),
        }
    }
    fn locale(&self) -> &'static LocaleElements {
        self.base.locale()
    }
}

impl FindContext for Fnd3 {
    fn occurrence(&self, occurrence: &str) -> Option<&dyn Table> {
        matches!(occurrence, "C" | "D").then_some(&self.base as &dyn Table)
    }
    fn related(&self, record: RecordId, occurrence: &str) -> Vec<RecordId> {
        match occurrence {
            "C" | "D" => self.children(record),
            _ => Vec::new(),
        }
    }
}

const FIELDS: [&str; 13] = [
    "t", "n", "d", "h", "ts", "id", "g", "u", "un", "uR", "uS", "C::t", "C::n",
];

/// (id, text, error, found ids); `2020` lists Q23's ids.
const TERMS: [(&str, &str, u16, &str); 24] = [
    ("Q01", "jean", 0, "2 3 31"),
    ("Q02", "Jean Dupont", 0, "2 3"),
    ("Q03", "\"Jean Dupont\"", 0, "2"),
    ("Q04", "dup", 0, "2 3 7 30"),
    ("Q05", "pont", 401, ""),
    ("Q06", "10", 0, "1 2 4 10 16 25"),
    ("Q07", "1,5", 0, "2 5 22 56"),
    ("Q08", "15/01/2020", 0, "2"),
    ("Q09", "élève", 0, "1 15 16"),
    ("Q10", "eleve", 0, "1 15 16"),
    ("Q11", "*", 0, "1 13"),
    ("Q12", "=jean", 401, ""),
    ("Q13", ">15", 0, "2 15 28"),
    ("Q14", "x?y", 0, "1 14"),
    ("Q15", "brown fox", 0, "1 18"),
    ("Q16", "strasse", 0, "1 2 19 20"),
    ("Q17", "", 400, ""),
    ("Q18", "zzzz", 401, ""),
    ("Q19", "jean martin", 0, "3"),
    ("Q20", "18", 0, "3 18 20 31"),
    ("Q21", "Dupontel", 0, "3 30"),
    ("Q22", "jean zzzz", 401, ""),
    ("Q23", "2020", 0, "2020"),
    ("Q24", "08:30:00", 401, ""),
];

fn today() -> i64 {
    cal15::cal::serial(2026, 12, 2)
}

fn code(r: &Result<Vec<RecordId>, FindError>) -> u16 {
    r.as_ref().map_or_else(FindError::code, |_| 0)
}

#[test]
fn fnd07_terms() {
    let qf = Fnd3::new(true);
    let all = qf.records();
    let q23: Vec<RecordId> = [2, 3, 4, 5].into_iter().chain(14..=32).collect();
    let mut failures = Vec::new();
    for (id, text, err, want) in TERMS {
        // Show All, then the step; the found set stays on an error.
        let mut found = all.clone();
        let got = quick_find(&qf, &qf, &FIELDS, text, today());
        if let Ok(ids) = &got {
            found = ids.clone();
        }
        let want_ids: Vec<RecordId> = match want {
            "2020" => q23.clone(),
            "" => all.clone(),
            w => w.split(' ').map(|i| i.parse().unwrap_or(0)).collect(),
        };
        let ok = code(&got) == err && found == want_ids;
        println!(
            "{id} {text:16} {:3} {} {}",
            code(&got),
            found.len(),
            if ok { "ok" } else { "FAIL" }
        );
        if !ok {
            failures.push(format!("{id} `{text}`: want {err} {want}, got {got:?}"));
        }
    }
    println!("FND-07 terms: {}/24", 24 - failures.len());
    assert!(
        failures.is_empty(),
        "{}",
        failures.join(
            "
"
        )
    );
}

/// S01: `jean`, then `Dupont` (the whole table, not the found set), then
/// `zzzz` (401, the found set unchanged).
#[test]
fn fnd07_s01_chain() {
    let qf = Fnd3::new(true);
    let mut found = qf.records();
    let mut log = Vec::new();
    for text in ["jean", "Dupont", "zzzz"] {
        let r = quick_find(&qf, &qf, &FIELDS, text, today());
        log.push(code(&r));
        if let Ok(ids) = r {
            found = ids;
        }
        log.push(found.len() as u16);
    }
    assert_eq!(log, [0, 3, 0, 4, 401, 4]);
    assert_eq!(found, [2, 3, 7, 30]);
}
