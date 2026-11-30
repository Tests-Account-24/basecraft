//! FND-03 §3: the 38 vectors of `fnd03.tsv` (from `transcribe_fnd03.py`)
//! on the `fnd3` file: the FND-01 data (`fnd_data.tsv`, records 1-33),
//! `g` = `Div ( id ; 10 )`, the occurrence `C` of the same table related
//! by `id = C::g`, and the unstored calculations `u` = `t`, `un` =
//! `n * 2`, `uR` = `Count ( C::id )` and `uS` = `Sum ( C::n )`, with
//! « Ne pas évaluer si toutes les rubriques référencées sont vides ».

#![allow(clippy::panic)]

use cal02::Number;
use fmfind::{
    FieldType, FindContext, FindError, Language, MemTable, RecordId, Request, Scope, Table,
    find_related,
};
use fmlocale::LocaleElements;

struct Fnd3 {
    base: MemTable,
    num: cal02::Locale,
}

impl Fnd3 {
    fn new() -> Self {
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
        (occurrence == "C").then_some(&self.base as &dyn Table)
    }
    fn related(&self, record: RecordId, occurrence: &str) -> Vec<RecordId> {
        match occurrence {
            "C" => self.children(record),
            _ => Vec::new(),
        }
    }
}

/// `Ct=a && Cn=b ‖ omit: t=c`; `Ct` is `C::t`.
fn requests(text: &str) -> Vec<Request> {
    text.split(" ‖ ")
        .map(|r| {
            let (omit, r) = match r.strip_prefix("omit: ") {
                Some(r) => (true, r),
                None => (false, r),
            };
            let criteria = r
                .split(" && ")
                .map(|c| {
                    let (f, v) = c.split_once('=').unwrap_or_else(|| panic!("bad vector"));
                    let f = match f.strip_prefix('C') {
                        Some(f) => format!("C::{f}"),
                        None => f.to_string(),
                    };
                    (f, v.to_string())
                })
                .collect();
            Request { omit, criteria }
        })
        .collect()
}

#[test]
fn fnd03_vectors() {
    let fnd3 = Fnd3::new();
    let today = cal15::cal::serial(2026, 11, 30);
    let all = fnd3.records();
    let mut found = all.clone();
    let mut sections: Vec<(String, usize, usize)> = Vec::new();
    let mut failures = Vec::new();
    for line in include_str!("fnd03.tsv").lines().skip(1) {
        let c: Vec<&str> = line.split('\t').collect();
        let (id, section, req, want, alerts) = (c[0], c[1], c[2], c[3], c[4]);
        let prev = found.clone();
        let (scope, req) = match req.strip_prefix("Restrict: ") {
            Some(r) => (Scope::Constrain(&prev), r),
            None => (Scope::New, req),
        };
        let got = find_related(&fnd3, &fnd3, &requests(req), scope, today);
        let ok = match &got {
            Ok(ids) => {
                found = ids.clone();
                alerts.is_empty() && ids.iter().map(|i| i.to_string()).eq(want.split(' '))
            }
            Err(FindError::NoRecords) => alerts == "A",
            Err(_) => false,
        };
        match sections.iter_mut().find(|s| s.0 == section) {
            Some(s) => {
                s.1 += 1;
                s.2 += usize::from(ok);
            }
            None => sections.push((section.to_string(), 1, usize::from(ok))),
        }
        if !ok {
            failures.push(format!(
                "{id} `{req}`: want {want:?} {alerts:?}, got {got:?}"
            ));
        }
    }
    for (s, n, ok) in &sections {
        println!("{s:62} {ok:3}/{n:3}");
    }
    let total: usize = sections.iter().map(|s| s.1).sum();
    println!("total {}/{total}", total - failures.len());
    assert_eq!(total, 38);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// 🔸 §2.2: criteria on two different occurrences in one request are each
/// met by a related record of their own occurrence. `C` and `D` are both
/// the children; `C::t = café` (child 17, n = 6) and `D::n = 7` (child 18)
/// find parent 1, where one occurrence `C` with both finds nothing (L06).
#[test]
fn two_occurrences_are_met_separately() {
    struct Two(Fnd3);
    impl FindContext for Two {
        fn occurrence(&self, o: &str) -> Option<&dyn Table> {
            matches!(o, "C" | "D").then_some(&self.0.base as &dyn Table)
        }
        fn related(&self, record: RecordId, _: &str) -> Vec<RecordId> {
            self.0.children(record)
        }
    }
    let two = Two(Fnd3::new());
    let r = |c: &[(&str, &str)]| Request {
        omit: false,
        criteria: c
            .iter()
            .map(|(f, v)| (f.to_string(), v.to_string()))
            .collect(),
    };
    let found = |req| find_related(&two.0, &two, &[req], Scope::New, 0);
    assert_eq!(found(r(&[("C::t", "café"), ("D::n", "7")])), Ok(vec![1]));
    assert_eq!(
        found(r(&[("C::t", "café"), ("C::n", "7")])),
        Err(FindError::NoRecords)
    );
    assert_eq!(
        found(r(&[("X::t", "café")])),
        Err(FindError::UnknownField("X::t".into()))
    );
}
