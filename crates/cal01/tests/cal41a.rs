//! CAL-41a v1.1 and CAL-41b v1.2: `ExecuteSQL` / `ExecuteSQLe`. Every §3
//! vector (Q01–Q10, B01–B07) and every §2 example, on the file `sql` of
//! CAL-41a annex A: 50 records of `fnd` with `t`, `n`, `d`, `h`, `ts`, the
//! stored calculation `id`, and `g`, the key of the relationships `C::g =
//! fnd::id` and `D::g = fnd::id` (CAL-20). Annex A does not list `g`: its
//! values here are `Int ( id / 10 )`, which every CAL-41b §2.1 result
//! matches (the join groups 10–19, 20–29, 30–33; the counts 10, 10, 9).
//! The design (system tables) has the occurrences `fnd`, `C`, `D`, the
//! base table `fnd` (129) and its fields: 5 made with the table (1–5) and
//! `t` … `g` (6–12), `ModCount` 21 for the table, 0 / 1 for the fields.
//! `cal41a_summary` and `cal41b_summary` print them all (`--nocapture`).
#![allow(clippy::panic)]

use cal01::design::{BaseTable, Field, Layout, LayoutObject, Occurrence, Relationship};
use cal01::{
    Context, Design, LocaleElements, MemoryContext, SqlTable, Value, data_viewer, evaluate,
};

fn loc() -> &'static LocaleElements {
    fmlocale::fr_fr()
}

struct Sql {
    mem: MemoryContext,
    table: SqlTable,
}

fn num(s: &str) -> Value {
    if s.is_empty() {
        return Value::Number(None);
    }
    let l = cal02::Locale {
        decimal: '.',
        month_first: false,
    };
    match cal02::text_to_number(s, &l) {
        Ok(Some(n)) => Value::number(n),
        _ => Value::Text(s.into()),
    }
}

fn micros(t: &str) -> i128 {
    let h: Vec<i128> = t.split(':').map(|x| x.parse().unwrap_or(0)).collect();
    (h[0] * 3600 + h[1] * 60 + h[2]) * 1_000_000
}

fn serial(d: &str) -> i64 {
    let p: Vec<i64> = d.split('-').map(|x| x.parse().unwrap_or(0)).collect();
    cal15::cal::serial(p[0], p[1], p[2])
}

fn date(d: &str) -> Value {
    if d.is_empty() {
        return Value::empty();
    }
    Value::Temporal(cal15::Value::Date {
        serial: serial(d),
        sep: None,
    })
}

fn time(t: &str) -> Value {
    if t.is_empty() {
        return Value::empty();
    }
    Value::Temporal(cal15::Value::Time {
        micros: micros(t),
        twelve_hour: false,
        hour_only: false,
    })
}

fn timestamp(s: &str) -> Value {
    let Some((d, t)) = s.split_once(' ') else {
        return Value::empty();
    };
    let us = (i128::from(serial(d)) - 1) * 86_400_000_000 + micros(t);
    Value::Temporal(cal15::Value::Timestamp(us, None))
}

/// CAL-41a annex A: (id, t, n, d, h, ts).
const DATA: &[(u32, &str, &str, &str, &str, &str)] = &[
    (1, "", "", "", "", ""),
    (
        2,
        "Jean Dupont",
        "1",
        "2020-01-15",
        "08:30:00",
        "2020-01-15 08:30:00",
    ),
    (
        3,
        "jean-pierre Martin",
        "2",
        "2020-01-16",
        "09:00:00",
        "2020-01-16 09:00:00",
    ),
    (
        4,
        "Marie",
        "10",
        "2020-02-01",
        "12:00:00",
        "2020-02-01 12:00:00",
    ),
    (
        5,
        "marié",
        "1.5",
        "2020-02-29",
        "23:59:59",
        "2020-02-29 23:59:59",
    ),
    (
        6,
        "MARIE",
        "-3",
        "2019-12-31",
        "00:00:00",
        "2019-12-31 00:00:00",
    ),
    (
        7,
        "Dupont & fils",
        "0",
        "2021-01-01",
        "13:45:30",
        "2021-01-01 13:45:30",
    ),
    (
        8,
        "l'été",
        "100",
        "2021-06-15",
        "08:30:00",
        "2021-06-15 08:30:00",
    ),
    (
        9,
        "abc123",
        "1000",
        "2022-10-10",
        "18:00:00",
        "2022-10-10 18:00:00",
    ),
    (
        10,
        "123abc",
        "12.5",
        "2023-05-05",
        "07:05:05",
        "2023-05-05 07:05:05",
    ),
    (11, "", "", "", "", ""),
    (
        12,
        "a b",
        "20",
        "2021-01-15",
        "10:00:00",
        "2021-01-15 10:00:00",
    ),
    (
        13,
        "test*",
        "-.5",
        "2022-01-15",
        "10:30:00",
        "2022-01-15 10:30:00",
    ),
    (
        14,
        "x?y",
        "3",
        "2020-03-01",
        "11:00:00",
        "2020-03-01 11:00:00",
    ),
    (
        15,
        "élève",
        "4",
        "2020-03-02",
        "11:30:00",
        "2020-03-02 11:30:00",
    ),
    (
        16,
        "Eleve",
        "5",
        "2020-03-03",
        "12:30:00",
        "2020-03-03 12:30:00",
    ),
    (
        17,
        "café crème",
        "6",
        "2020-03-04",
        "14:00:00",
        "2020-03-04 14:00:00",
    ),
    (
        18,
        "the quick brown fox",
        "7",
        "2020-03-05",
        "15:00:00",
        "2020-03-05 15:00:00",
    ),
    (
        19,
        "Straße",
        "8",
        "2020-03-06",
        "16:00:00",
        "2020-03-06 16:00:00",
    ),
    (
        20,
        "strasse",
        "9",
        "2020-03-07",
        "17:00:00",
        "2020-03-07 17:00:00",
    ),
    (
        21,
        "o'neil",
        "11",
        "2020-03-08",
        "18:00:00",
        "2020-03-08 18:00:00",
    ),
    (
        22,
        "1,5",
        "1.5",
        "2020-03-09",
        "19:00:00",
        "2020-03-09 19:00:00",
    ),
    (
        23,
        "12",
        "12",
        "2020-03-10",
        "20:00:00",
        "2020-03-10 20:00:00",
    ),
    (
        24,
        "2",
        "2",
        "2020-03-11",
        "21:00:00",
        "2020-03-11 21:00:00",
    ),
    (
        25,
        "10",
        "10",
        "2020-03-12",
        "22:00:00",
        "2020-03-12 22:00:00",
    ),
    (
        26,
        "@home",
        "13",
        "2020-03-13",
        "06:00:00",
        "2020-03-13 06:00:00",
    ),
    (
        27,
        "#1",
        "14",
        "2020-03-14",
        "05:00:00",
        "2020-03-14 05:00:00",
    ),
    (
        28,
        "e-mail",
        "15",
        "2020-03-15",
        "04:00:00",
        "2020-03-15 04:00:00",
    ),
    (
        29,
        "a\"b",
        "16",
        "2020-03-16",
        "03:00:00",
        "2020-03-16 03:00:00",
    ),
    (
        30,
        "Dupontel",
        "17",
        "2020-03-17",
        "02:00:00",
        "2020-03-17 02:00:00",
    ),
    (
        31,
        "jean",
        "18",
        "2020-03-18",
        "01:00:00",
        "2020-03-18 01:00:00",
    ),
    (
        32,
        "  espaces  ",
        "19",
        "2020-03-19",
        "",
        "2020-03-19 00:00:00",
    ),
    (33, "x", "abc", "", "25:00:00", ""),
    (52, "", "", "2026-03-05", "", ""),
    (53, "", "", "2019-05-15", "", ""),
    (54, "", "", "2025-03-05", "", ""),
    (55, "", "", "2026-11-15", "", ""),
    (56, "", "", "2026-05-01", "", ""),
    (57, "ab", "", "", "", ""),
    (58, "a@b", "", "", "", ""),
    (59, "a#b", "", "", "", ""),
    (60, "ac", "", "", "", ""),
    (61, "a@c", "", "", "", ""),
    (62, "a#c", "", "", "", ""),
    (63, "aa", "", "", "", ""),
    (64, "@b", "", "", "", ""),
    (65, "#b", "", "", "", ""),
    (66, "b", "", "", "", ""),
    (67, "a-b", "", "", "", ""),
    (68, "a b", "", "", "", ""),
];

/// The fields of `fnd`: (id, name, kind, type).
const FIELDS: &[(u32, &str, &str, &str)] = &[
    (1, "PrimaryKey", "Standard", "Text"),
    (2, "CreationTimestamp", "Standard", "Timestamp"),
    (3, "CreatedBy", "Standard", "Text"),
    (4, "ModificationTimestamp", "Standard", "Timestamp"),
    (5, "ModifiedBy", "Standard", "Text"),
    (6, "t", "Standard", "Text"),
    (7, "n", "Standard", "Number"),
    (8, "d", "Standard", "Date"),
    (9, "h", "Standard", "Time"),
    (10, "ts", "Standard", "Timestamp"),
    (11, "id", "StoredCalc", "Number"),
    (12, "g", "StoredCalc", "Number"),
];

/// CAL-41b §2.7: the value lists observed (id, name, source).
const VALUE_LISTS: &[(u32, &str, &str)] = &[
    (1, "f1", "Field"),
    (2, "c1", "Custom"),
    (9, "r1", "Related"),
    (12, "e1", "External"),
];

impl Sql {
    fn new() -> Self {
        let rows = DATA
            .iter()
            .map(|(id, t, n, d, h, ts)| {
                vec![
                    Value::Text((*t).into()),
                    num(n),
                    date(d),
                    time(h),
                    timestamp(ts),
                    num(&id.to_string()),
                    num(&(id / 10).to_string()),
                ]
            })
            .collect();
        Sql {
            mem: MemoryContext {
                table: "fnd".into(),
                fields: vec![("fnd".into(), "t".into(), Value::empty())],
                ..MemoryContext::default()
            },
            table: SqlTable {
                ids: None,
                columns: FIELDS[5..]
                    .iter()
                    .map(|f| (f.1.to_string(), f.3.to_string()))
                    .collect(),
                rows,
            },
        }
    }
}

impl Context for Sql {
    fn field(&self, table: Option<&str>, name: &str) -> Result<Value, u32> {
        self.mem.field(table, name)
    }
    fn variable(&self, name: &str, rep: i64) -> Value {
        self.mem.variable(name, rep)
    }
    fn set_variable(&mut self, name: &str, rep: i64, value: Value) {
        self.mem.set_variable(name, rep, value);
    }
    fn current_year(&self) -> i32 {
        2026
    }
    /// The occurrences `fnd`, `C` and `D` of the table `fnd` (CAL-20).
    fn sql_table(&self, name: &str) -> Option<SqlTable> {
        ["fnd", "C", "D"]
            .iter()
            .any(|o| o.eq_ignore_ascii_case(name))
            .then(|| self.table.clone())
    }
    fn design(&self) -> Option<&dyn Design> {
        Some(self)
    }
}

impl Design for Sql {
    fn file_name(&self) -> String {
        "sql".into()
    }
    fn database_names(&self) -> Vec<String> {
        vec!["sql".into()]
    }
    fn window_names(&self) -> Vec<String> {
        vec!["sql".into()]
    }
    fn context_occurrence(&self) -> Option<u32> {
        Some(1_065_089)
    }
    fn tables(&self) -> Vec<BaseTable> {
        vec![BaseTable {
            id: 129,
            name: "fnd".into(),
            comment: String::new(),
        }]
    }
    fn occurrences(&self) -> Vec<Occurrence> {
        [("fnd", 1_065_089), ("C", 1_065_090), ("D", 1_065_091)]
            .iter()
            .map(|(n, id)| Occurrence {
                id: *id,
                name: (*n).into(),
                table: 129,
                file: String::new(),
            })
            .collect()
    }
    fn fields(&self, table: u32) -> Vec<Field> {
        if table != 129 {
            return vec![];
        }
        FIELDS
            .iter()
            .map(|(id, name, kind, ty)| Field {
                id: *id,
                name: (*name).into(),
                kind: (*kind).into(),
                data_type: (*ty).into(),
                repetitions: 1,
                ..Field::default()
            })
            .collect()
    }
    fn layouts(&self) -> Vec<Layout> {
        vec![]
    }
    fn layout_objects(&self, _layout: u32) -> Vec<LayoutObject> {
        vec![]
    }
    fn scripts(&self) -> Vec<(u32, String)> {
        vec![]
    }
    /// CAL-41b §2.7: 15 lists, four of them known (`c1`, `e1`, `f1`,
    /// `r1`); `v01` … `v11` stand for the other eleven. In id order, so
    /// `FileMaker_ValueLists` has to sort them by name.
    fn value_lists(&self) -> Vec<(u32, String)> {
        let mut v: Vec<(u32, String)> = VALUE_LISTS
            .iter()
            .map(|(id, n, _)| (*id, (*n).to_string()))
            .collect();
        let free = (3..=15).filter(|i| !VALUE_LISTS.iter().any(|l| l.0 == *i));
        v.extend(
            free.enumerate()
                .map(|(k, id)| (id, format!("v{:02}", k + 1))),
        );
        v.sort_by_key(|l| l.0);
        v
    }
    fn value_list_source(&self, id: u32) -> String {
        VALUE_LISTS
            .iter()
            .find(|l| l.0 == id)
            .map_or("Custom", |l| l.2)
            .into()
    }
    fn value_list_items(&self, _id: u32) -> Vec<String> {
        vec![]
    }
    fn relationships(&self) -> Vec<Relationship> {
        vec![]
    }
    /// CAL-41b §2.5: 21 for the table, 0 for the five fields made with it,
    /// 1 for the others.
    fn mod_count(&self, _table: u32, field: Option<u32>) -> u32 {
        match field {
            None => 21,
            Some(f) => u32::from(f > 5),
        }
    }
}

fn q(s: &str) -> String {
    format!("\"{}\"", s.replace('"', "\\\""))
}

/// `ExecuteSQL ( query ; f ; r {; args} )` as a formula.
fn sql(f: &str, query: &str, fs: &str, rs: &str, args: &[&str]) -> String {
    let mut s = format!("{f} ( {} ; {} ; {}", q(query), q(fs), q(rs));
    for a in args {
        s.push_str(" ; ");
        s.push_str(a);
    }
    s + " )"
}

/// How a vector is read.
enum Read {
    /// `Set Variable` then read: the text of the result.
    Calc,
    /// `EvaluationError` of the expression.
    Error,
    /// The Data Viewer.
    Viewer,
}

type Vector = (&'static str, Read, String, String);

fn x(query: &str, fs: &str, rs: &str) -> String {
    sql("ExecuteSQL", query, fs, rs, &[])
}

fn xa(query: &str, fs: &str, rs: &str, a: &[&str]) -> String {
    sql("ExecuteSQL", query, fs, rs, a)
}

fn e(query: &str) -> String {
    sql("ExecuteSQLe", query, "", "", &[])
}

const SYNTAX: &str = "There is an error in the syntax of the query.";

fn cal41a() -> Vec<Vector> {
    use Read::*;
    let leak = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
    let syn = |p: usize| leak(format!("? ERROR: FQL0001/(1:{p}): {SYNTAX}"));
    let col = |p: usize| {
        leak(format!(
            "? ERROR: FQL0007/(1:{p}): The column named \"zz\" does not exist in any table in the column reference's scope."
        ))
    };
    let table = |p: usize| {
        leak(format!(
            "? ERROR: FQL0002/(1:{p}): The table named \"zz\" does not exist."
        ))
    };
    let v: Vec<(&'static str, Read, String, &str)> = vec![
        // §3
        (
            "Q01",
            Calc,
            x("SELECT id, t FROM fnd WHERE id <= 3 ORDER BY id", "|", "~"),
            "1|~2|Jean Dupont~3|jean-pierre Martin",
        ),
        (
            "Q02",
            Calc,
            x(
                "SELECT 'x,y', 1.5, 2, NULL, 'it''s' FROM fnd WHERE id = 1",
                "",
                "",
            ),
            "x,y,1.5,2,,it's",
        ),
        (
            "Q03",
            Calc,
            x(
                "SELECT 1/3, 1e3, -0.5, 100000000000000000000, 2*0.1 FROM fnd WHERE id = 1",
                "|",
                "",
            ),
            ".3333333333333333|1000|-.5|1.0E+20|.2",
        ),
        (
            "Q04",
            Calc,
            x(
                "SELECT id, d, ts FROM fnd WHERE d IS NOT NULL ORDER BY id FETCH FIRST 3 ROWS ONLY",
                "|",
                "~",
            ),
            "2|2020-01-15|2020-01-15 08:30:00~3|2020-01-16|2020-01-16 09:00:00~4|2020-02-01|2020-02-01 12:00:00",
        ),
        (
            "Q05",
            Calc,
            x("SELECT COUNT(*) FROM fnd WHERE t = 'marie'", "", ""),
            "0",
        ),
        (
            "Q06",
            Calc,
            xa("SELECT id FROM fnd WHERE id = ?", "", "", &["\"3\""]),
            "3",
        ),
        (
            "Q07",
            Calc,
            x("SELECT id FROM fnd WHERE d = '2020-01-15'", "", ""),
            "",
        ),
        ("Q08", Calc, x("SELEC id FROM fnd", "", ""), "?"),
        ("Q09", Calc, e("SELECT id FROM zz"), table(15)),
        (
            "Q10",
            Calc,
            x("SELECT id FROM fnd WHERE id > 1000", "", ""),
            "",
        ),
        // §2.1
        (
            "2.1a",
            Calc,
            x("select id from FND where ID = 2", "", ""),
            "2",
        ),
        (
            "2.1b",
            Calc,
            x("SELECT \"id\" FROM \"fnd\" WHERE \"t\" = 'x'", "", ""),
            "33",
        ),
        (
            "2.1c",
            Calc,
            x("SELECT 'it''s' FROM fnd WHERE id = 1", "", ""),
            "it's",
        ),
        // §2.2
        (
            "2.2a",
            Calc,
            x("SELECT id FROM fnd WHERE id < 3 ORDER BY id", "", ""),
            "1\r2",
        ),
        (
            "2.2b",
            Calc,
            x("SELECT id, id FROM fnd WHERE id < 3 ORDER BY id", "=", "~"),
            "1=1~2=2",
        ),
        (
            "2.2c",
            Calc,
            x("SELECT t, n FROM fnd WHERE id = 1", "", ""),
            ",",
        ),
        // §2.3
        (
            "2.3a",
            Calc,
            x("SELECT n FROM fnd WHERE id = 33", "", ""),
            "",
        ),
        (
            "2.3b",
            Calc,
            x("SELECT CAST(n AS VARCHAR) FROM fnd WHERE id = 33", "", ""),
            "abc",
        ),
        (
            "2.3c",
            Calc,
            x(
                "SELECT COUNT(*) FROM fnd WHERE id = 33 AND n IS NOT NULL",
                "",
                "",
            ),
            "1",
        ),
        (
            "2.3d",
            Calc,
            x("SELECT t FROM fnd WHERE id = 22", "", ""),
            "1,5",
        ),
        (
            "2.3e",
            Calc,
            x("SELECT n / 0 FROM fnd WHERE id = 2", "", ""),
            "",
        ),
        (
            "2.3f",
            Calc,
            x("SELECT t || '!' FROM fnd WHERE id = 1", "", ""),
            "!",
        ),
        (
            "2.3g",
            Calc,
            x(
                "SELECT n FROM fnd WHERE id IN (5, 13, 22) ORDER BY id",
                "",
                "~",
            ),
            "1.5~-.5~1.5",
        ),
        (
            "2.3h",
            Calc,
            x("SELECT AVG(n) FROM fnd", "", ""),
            "44.4666666666666667",
        ),
        // §2.4
        (
            "2.4a",
            Calc,
            xa(
                "SELECT id FROM fnd WHERE id = ? OR id = ?",
                "",
                "~",
                &["2", "4"],
            ),
            "2~4",
        ),
        (
            "2.4b",
            Calc,
            xa(
                "SELECT id FROM fnd WHERE d = ?",
                "",
                "",
                &["Date ( 1 ; 15 ; 2020 )"],
            ),
            "2",
        ),
        (
            "2.4c",
            Calc,
            x("SELECT id FROM fnd WHERE d = DATE '2020-01-15'", "", ""),
            "2",
        ),
        // §2.5
        (
            "2.5a",
            Calc,
            x("SELECT COUNT(*) FROM fnd WHERE t = 'Marie'", "", ""),
            "1",
        ),
        (
            "2.5b",
            Calc,
            x("SELECT id FROM fnd WHERE t LIKE 'm%'", "", "~"),
            "5",
        ),
        (
            "2.5c",
            Calc,
            x(
                "SELECT DISTINCT t FROM fnd WHERE id IN (4, 6) ORDER BY t",
                "",
                "~",
            ),
            "MARIE~Marie",
        ),
        (
            "2.5d",
            Calc,
            x(
                "SELECT t FROM fnd WHERE t IS NOT NULL ORDER BY t FETCH FIRST 10 ROWS ONLY",
                "",
                "~",
            ),
            "#1~#b~1,5~10~12~123abc~2~@b~@home~Dupont & fils",
        ),
        (
            "2.5e",
            Calc,
            x(
                "SELECT t FROM fnd WHERE t IN ('e-mail', '  espaces  ', 'jean') ORDER BY t",
                "",
                "~",
            ),
            "e-mail~  espaces  ~jean",
        ),
        (
            "2.5f",
            Calc,
            x(
                "SELECT t FROM fnd WHERE t IN ('MARIE', 'Marie', 'Straße', 'a b') ORDER BY t",
                "",
                "~",
            ),
            "MARIE~Marie~Straße~a b~a b",
        ),
        (
            "2.5g",
            Calc,
            x(
                "SELECT t FROM fnd ORDER BY t DESC FETCH FIRST 1 ROWS ONLY",
                "",
                "",
            ),
            "élève",
        ),
        (
            "2.5h",
            Calc,
            x(
                "SELECT id FROM fnd ORDER BY t, id FETCH FIRST 1 ROWS ONLY",
                "",
                "",
            ),
            "1",
        ),
        (
            "2.5i",
            Calc,
            x(
                "SELECT id, n FROM fnd ORDER BY n DESC FETCH FIRST 3 ROWS ONLY",
                "|",
                "~",
            ),
            "33|~9|1000~8|100",
        ),
        // §2.6
        ("2.6a", Calc, x("SELECT COUNT(*) FROM fnd", "", ""), "50"),
        (
            "2.6b",
            Calc,
            x(
                "SELECT SUM(n), AVG(n), MIN(n), MAX(n), COUNT(n) FROM fnd",
                "|",
                "",
            ),
            "1334|44.4666666666666667|-3|1000|31",
        ),
        (
            "2.6c",
            Calc,
            x(
                "SELECT id FROM fnd WHERE id IN (2, 4) OR t = 'x' ORDER BY id DESC",
                "",
                "~",
            ),
            "33~4~2",
        ),
        (
            "2.6d",
            Calc,
            x("SELECT id FROM fnd WHERE id BETWEEN 3 AND 5", "", "~"),
            "3~4~5",
        ),
        (
            "2.6e",
            Calc,
            x(
                "SELECT id FROM fnd WHERE id < 4 ORDER BY id OFFSET 1 ROWS",
                "",
                "~",
            ),
            "2~3",
        ),
        (
            "2.6f",
            Calc,
            x(
                "SELECT id FROM fnd ORDER BY id DESC FETCH FIRST 3 ROWS ONLY",
                "",
                "~",
            ),
            "68~67~66",
        ),
        (
            "2.6g",
            Calc,
            x(
                "SELECT t, COUNT(*) FROM fnd GROUP BY t HAVING COUNT(*) > 1 ORDER BY t",
                "|",
                "~",
            ),
            "|7~a b|2",
        ),
        (
            "2.6h",
            Calc,
            x("SELECT COUNT(*) FROM fnd WHERE n IS NULL", "", ""),
            "19",
        ),
        (
            "2.6i",
            Calc,
            x("SELECT COUNT(*) FROM fnd WHERE d IS NOT NULL", "", ""),
            "35",
        ),
        // §2.7, the position table
        ("2.7a", Calc, e("SELEC id FROM fnd"), syn(1)),
        ("2.7b", Calc, e("  SELEC id"), syn(3)),
        ("2.7c", Calc, e("SELECT id FROM fnd WHERE"), syn(20)),
        (
            "2.7d",
            Calc,
            e("SELECT id FROM fnd WHERE id = = 1"),
            syn(20),
        ),
        (
            "2.7e",
            Calc,
            e("SELECT id FROM fnd WHERE t LIKE '%' ESCAPE ''"),
            syn(37),
        ),
        (
            "2.7f",
            Calc,
            e("SELECT POSITION('D' IN t) FROM fnd"),
            syn(8),
        ),
        ("2.7g", Calc, e("SELECT id FROM zz"), table(15)),
        ("2.7h", Calc, e("SELECT  id  FROM  zz"), table(18)),
        ("2.7i", Calc, e("SELECT id¶FROM zz"), table(15)),
        ("2.7j", Calc, e("SELECT zz FROM fnd"), col(7)),
        ("2.7k", Calc, e("SELECT id, zz FROM fnd"), col(11)),
        ("2.7l", Calc, e("SELECT id FROM fnd WHERE zz = 1"), col(25)),
        ("2.7m", Calc, e("SELECT id FROM fnd ORDER BY zz"), col(28)),
        (
            "2.7n",
            Calc,
            e("SELECT f.zz FROM fnd f"),
            "? ERROR: FQL0009/(1:7): The column named \"zz\" does not exist in table \"f\".",
        ),
        (
            "2.7o",
            Calc,
            e("SELECT LEN(t) FROM fnd"),
            "? ERROR: FQL0030/(1:7): \"LEN\" is an invalid function.",
        ),
        // §2.7, EvaluationError
        ("2.7p", Error, x("SELEC id FROM fnd", "", ""), "8310"),
        ("2.7q", Error, x("SELECT id FROM fnd WHERE", "", ""), "8310"),
        ("2.7r", Error, x("SELECT id FROM zz", "", ""), "8309"),
        ("2.7s", Error, x("SELECT zz FROM fnd", "", ""), "8309"),
        ("2.7t", Error, x("SELECT f.zz FROM fnd f", "", ""), "8309"),
        ("2.7u", Error, x("SELECT LEN(t) FROM fnd", "", ""), "8309"),
        // §2.7, the Data Viewer and a calculation
        (
            "2.7v",
            Viewer,
            x("SELEC id FROM fnd", "", "") + " & \"+\"",
            syn(1),
        ),
        (
            "2.7w",
            Calc,
            x("SELEC id FROM fnd", "", "") + " & \"+\"",
            "?+",
        ),
        (
            "2.7x",
            Calc,
            sql(
                "ExecuteSQLe",
                "SELECT id FROM fnd WHERE id <= 3 ORDER BY id",
                "",
                "~",
                &[],
            ),
            "1~2~3",
        ),
        // §2.8
        (
            "2.8",
            Calc,
            x(
                "SELECT c.g, f.id FROM fnd f JOIN C c ON c.g = f.id FETCH FIRST 3 ROWS ONLY",
                "|",
                "~",
            ),
            "1|1~1|1~1|1",
        ),
    ];
    v.into_iter()
        .map(|(id, how, f, want)| (id, how, f, want.to_string()))
        .collect()
}

fn cal41b() -> Vec<Vector> {
    use Read::*;
    let one = |expr: &str| x(&format!("SELECT {expr} FROM fnd WHERE id = 2"), "|", "~");
    let on4 = |expr: &str| x(&format!("SELECT {expr} FROM fnd WHERE id = 4"), "|", "~");
    let invalid = |f: &str| {
        (
            e(&format!("SELECT {f}(t) FROM fnd")),
            format!("? ERROR: FQL0030/(1:7): \"{f}\" is an invalid function."),
        )
    };
    let join: Vec<String> = (1..=3)
        .flat_map(|f| {
            let last = if f == 3 { 33 } else { f * 10 + 9 };
            (f * 10..=last).map(move |c| format!("{f}|{c}"))
        })
        .collect();
    let mut v: Vec<(&'static str, Read, String, String)> = vec![
        // §3
        (
            "B01",
            Calc,
            x(
                "SELECT f.id, c.id FROM fnd f LEFT OUTER JOIN C c ON c.id = f.id + 100 WHERE f.id <= 2",
                "|",
                "~",
            ),
            "1|~2|".into(),
        ),
        (
            "B02",
            Calc,
            x(
                "SELECT id FROM fnd WHERE n = (SELECT MAX(n) FROM fnd)",
                "",
                "",
            ),
            "9".into(),
        ),
        (
            "B03",
            Calc,
            x("SELECT DAYNAME(d) FROM fnd WHERE id = 2", "", ""),
            "mercredi".into(),
        ),
        (
            "B04",
            Calc,
            x("SELECT ts + 1 FROM fnd WHERE id = 2", "", ""),
            "2020-01-15 08:30:01".into(),
        ),
        (
            "B05",
            Calc,
            x("SELECT * FROM FileMaker_Tables", "|", "~"),
            "C|1065090|fnd|sql|21~D|1065091|fnd|sql|21~fnd|1065089|fnd|sql|21".into(),
        ),
        (
            "B06",
            Calc,
            e("SELECT LEN(t) FROM fnd"),
            "? ERROR: FQL0030/(1:7): \"LEN\" is an invalid function.".into(),
        ),
        (
            "B07",
            Calc,
            e("DELETE FROM fnd WHERE id = 99999"),
            "? ERROR:  (3): Unavailable command".into(),
        ),
        // §2.1
        (
            "2.1a",
            Calc,
            x(
                "SELECT f.id, c.id FROM fnd f JOIN C c ON c.g = f.id WHERE f.id <= 3 ORDER BY f.id, c.id",
                "|",
                "~",
            ),
            join.join("~"),
        ),
        (
            "2.1b",
            Calc,
            x("SELECT COUNT(*) FROM fnd f, D d WHERE f.id = d.id", "", ""),
            "50".into(),
        ),
        (
            "2.1c",
            Calc,
            x(
                "SELECT g, COUNT(*) FROM C GROUP BY g ORDER BY 2 DESC FETCH FIRST 3 ROWS ONLY",
                "|",
                "~",
            ),
            "1|10~2|10~0|9".into(),
        ),
        (
            "2.1d",
            Calc,
            x(
                "SELECT id FROM fnd WHERE id IN (SELECT id FROM fnd WHERE n > 50) ORDER BY id",
                "",
                "~",
            ),
            "8~9~33".into(),
        ),
        (
            "2.1e",
            Calc,
            x(
                "SELECT COUNT(*) FROM fnd f WHERE EXISTS (SELECT 1 FROM fnd g WHERE g.n = f.n AND g.id <> f.id)",
                "",
                "",
            ),
            "8".into(),
        ),
        (
            "2.1f",
            Calc,
            x(
                "SELECT id FROM fnd UNION SELECT id + 1000 FROM fnd WHERE id < 3 ORDER BY 1 DESC FETCH FIRST 3 ROWS ONLY",
                "",
                "~",
            ),
            "1002~1001~68".into(),
        ),
    ];
    // §2.2, record 2 unless stated.
    let f22: &[(&str, &str)] = &[
        ("UPPER(t), LOWER(t)", "JEAN DUPONT|jean dupont"),
        ("LENGTH(t)", "11"),
        ("SUBSTRING(t, 2, 3), SUBSTR(t, 2, 3)", "ean|ean"),
        ("LEFT(t, 3), RIGHT(t, 3)", "Jea|ont"),
        ("TRIM('  x  '), LTRIM('  x'), RTRIM('x  ')", "x|x|x"),
        ("CHR(65)", "A"),
        ("SPACE(2) || '|'", "  |"),
        ("ABS(-2), SIGN(-3)", "2|-1"),
        ("ROUND(2.567, 2)", "2.57"),
        ("FLOOR(-1.5), CEILING(-1.5)", "-2|-1"),
        ("INT(2.7)", "2"),
        ("MOD(7, 3)", "1"),
        ("SQRT(2)", "1.414213562373095"),
        ("EXP(1)", "2.7182818284590452"),
        ("LN(10)", "2.3025850929940457"),
        ("LOG(100)", "2"),
        ("PI()", "3.1415926535897932"),
        ("YEAR(d), MONTH(d), DAY(d)", "2020|1|15"),
        ("HOUR(ts), MINUTE(ts), SECOND(ts)", "8|30|0"),
        ("DAYOFWEEK(d)", "4"),
        ("DAYNAME(d), MONTHNAME(d)", "mercredi|janvier"),
        ("STRVAL(n)", "1"),
        ("NUMVAL('12')", "12"),
        ("DATEVAL('2020-01-02')", "2020-01-02"),
        ("CAST('12' AS NUMERIC) + 1", "13"),
        ("CAST('2020-05-06' AS DATE)", "2020-05-06"),
        ("COALESCE(NULL, 'x')", "x"),
        ("NULLIF(1, 1)", ""),
        // §2.4
        ("d + 1, d - 1", "2020-01-16|2020-01-14"),
        ("DATE '2020-01-31' + 1", "2020-02-01"),
        ("TIMESTAMP '2020-01-01 10:00:00'", "2020-01-01 10:00:00"),
        ("TIME '10:20:30'", "10:20:30"),
        ("h", "08:30:00"),
        ("CURRENT_DATE - CURRENT_DATE", "0"),
        ("CURRENT_TIME - CURRENT_TIME", "00:00:00"),
        ("CURRENT_TIMESTAMP - CURRENT_TIMESTAMP", "00:00:00"),
    ];
    const IDS22: [&str; 36] = [
        "2.2a", "2.2b", "2.2c", "2.2d", "2.2e", "2.2f", "2.2g", "2.2h", "2.2i", "2.2j", "2.2k",
        "2.2l", "2.2m", "2.2n", "2.2o", "2.2p", "2.2q", "2.2r", "2.2s", "2.2t", "2.2u", "2.2v",
        "2.2w", "2.2x", "2.2y", "2.2z", "2.2A", "2.2B", "2.4a", "2.4b", "2.4c", "2.4d", "2.4e",
        "2.4f", "2.4g", "2.4h",
    ];
    for (id, (expr, want)) in IDS22.iter().zip(f22) {
        v.push((id, Calc, one(expr), (*want).into()));
    }
    v.extend([
        (
            "2.2C",
            Calc,
            on4("CAST(n AS VARCHAR), CAST(d AS VARCHAR)"),
            "10|2020-02-01".into(),
        ),
        (
            "2.2D",
            Calc,
            on4("CASE WHEN n > 5 THEN 'big' ELSE 'small' END"),
            "big".into(),
        ),
        (
            "2.4i",
            Calc,
            x("SELECT h FROM fnd WHERE id = 33", "", ""),
            "25:00:00".into(),
        ),
        (
            "2.4j",
            Calc,
            x("SELECT t FROM fnd WHERE t LIKE '_ean%'", "", "~"),
            "Jean Dupont~jean-pierre Martin~jean".into(),
        ),
    ]);
    // §2.3
    for (id, f) in [
        ("2.3a", "LEN"),
        ("2.3b", "LOCATE"),
        ("2.3c", "NVL"),
        ("2.3d", "POWER"),
        ("2.3e", "REPLACE"),
        ("2.3f", "TRUNC"),
    ] {
        let (formula, want) = invalid(f);
        v.push((id, Calc, formula, want));
    }
    let syn = |p: usize| format!("? ERROR: FQL0001/(1:{p}): {SYNTAX}");
    v.extend([
        (
            "2.3g",
            Calc,
            e("SELECT POSITION('D' IN t) FROM fnd"),
            syn(8),
        ),
        ("2.3h", Calc, e("SELECT CHAR_LENGTH(t) FROM fnd"), syn(8)),
        (
            "2.3i",
            Calc,
            e("SELECT id FROM fnd WHERE t LIKE 'a%' ESCAPE '\\'"),
            syn(38),
        ),
        ("2.3j", Error, x("SELECT NVL(t) FROM fnd", "", ""), "8309".into()),
        (
            "2.3k",
            Error,
            x("SELECT CHAR_LENGTH(t) FROM fnd", "", ""),
            "8310".into(),
        ),
        // §2.5
        (
            "2.5a",
            Calc,
            x(
                "SELECT TableName, TableId, BaseTableName, BaseFileName, ModCount FROM FileMaker_Tables",
                "|",
                "~",
            ),
            "C|1065090|fnd|sql|21~D|1065091|fnd|sql|21~fnd|1065089|fnd|sql|21".into(),
        ),
        (
            "2.5b",
            Calc,
            x(
                "SELECT TableName, FieldName FROM FileMaker_Fields WHERE FieldName = 't'",
                "|",
                "~",
            ),
            "C|t~D|t~fnd|t".into(),
        ),
        (
            "2.5c",
            Calc,
            x(
                "SELECT FieldName, FieldType, FieldId, FieldClass, FieldReps, ModCount FROM FileMaker_Fields WHERE TableName = 'fnd' AND FieldId >= 5",
                "|",
                "~",
            ),
            "ModifiedBy|varchar|5|Normal|1|0~t|varchar|6|Normal|1|1~n|decimal|7|Normal|1|1~d|date|8|Normal|1|1~h|time|9|Normal|1|1~ts|timestamp|10|Normal|1|1~id|decimal|11|Calculated|1|1~g|decimal|12|Calculated|1|1".into(),
        ),
        (
            "2.5d",
            Calc,
            x("SELECT COUNT(*) FROM FileMaker_Fields", "", ""),
            "36".into(),
        ),
        (
            "2.5e",
            Calc,
            x(
                "SELECT BaseTableName, BaseTableId, Source, ModCount FROM FileMaker_BaseTables",
                "|",
                "~",
            ),
            "fnd|129|<Internal>|21".into(),
        ),
        (
            "2.5f",
            Calc,
            x(
                "SELECT * FROM FileMaker_BaseTableFields WHERE FieldName = 'id'",
                "|",
                "~",
            ),
            "fnd|id|decimal|11|Calculated|1|1".into(),
        ),
        (
            "2.5g",
            Calc,
            x("SELECT COUNT(*) FROM FileMaker_BaseTableFields", "", ""),
            "12".into(),
        ),
        // §2.6
        (
            "2.6a",
            Calc,
            e("INSERT INTO fnd (t) VALUES ('x')"),
            "? ERROR:  (3): Unavailable command".into(),
        ),
        (
            "2.6b",
            Calc,
            e("UPDATE fnd SET t = 'x'"),
            "? ERROR:  (3): Unavailable command".into(),
        ),
        (
            "2.6c",
            Calc,
            x("DELETE FROM fnd WHERE id = 99999", "", ""),
            "?".into(),
        ),
    ]);
    v
}

/// CAL-41b v1.1 §2.7. Record 1 has every column empty but `id` (1) and
/// `g` (0): `SELECT *` gives `,,,,,1,0`.
fn cal41b_27() -> Vec<Vector> {
    use Read::*;
    let one = |expr: &str| x(&format!("SELECT {expr} FROM fnd WHERE id = 1"), "", "");
    let grouped = "SELECT t, COUNT(*) FROM fnd";
    // v1.2: FQL0025 at the 0-based offset of the first SELECT item.
    let ng = |col: usize| {
        format!(
            "? ERROR: FQL0025/(1:{col}): All non-aggregated column references in the SELECT list and HAVING clause must be in the GROUP BY clause."
        )
    };
    let not_grouped = ng(7);
    let not_grouped = not_grouped.as_str();
    let (ng8, ng7) = (ng(8), ng(7));
    let wrapped = format!("\"[\" & {} & \"]\"", x(grouped, "", ""));
    let v: Vec<(&'static str, Read, String, &str)> = vec![
        // alias.*
        (
            "b2.7a",
            Calc,
            x("SELECT * FROM fnd WHERE id = 1", "", ""),
            ",,,,,1,0",
        ),
        (
            "b2.7b",
            Calc,
            x("SELECT f.* FROM fnd f WHERE f.id = 1", "", ""),
            ",,,,,1,0",
        ),
        (
            "b2.7b0",
            Error,
            x("SELECT f.* FROM fnd f WHERE f.id = 1", "", ""),
            "0",
        ),
        (
            "b2.7c",
            Calc,
            x(
                "SELECT f.*, g.id FROM fnd f JOIN fnd g ON f.id = g.id WHERE f.id = 1",
                "",
                "",
            ),
            ",,,,,1,0,1",
        ),
        (
            "b2.7c2",
            Calc,
            x(
                "SELECT c.id, f.* FROM fnd f JOIN C c ON c.g = f.id WHERE f.id = 3 AND c.id = 30",
                "|",
                "~",
            ),
            "30|jean-pierre Martin|2|2020-01-16|09:00:00|2020-01-16 09:00:00|3|0",
        ),
        // + and - between texts
        ("b2.7d", Calc, one("t + '/' + CAST(n AS VARCHAR)"), "/"),
        ("b2.7d0", Error, one("t + '/' + CAST(n AS VARCHAR)"), "0"),
        ("b2.7e", Calc, one("'a' + 'b'"), "ab"),
        ("b2.7f", Calc, one("'a  ' - 'b'"), "ab  "),
        ("b2.7g", Calc, one("'a' - 'b'"), "ab"),
        // aggregate without GROUP BY
        ("b2.7h", Error, x(grouped, "", ""), "8309"),
        ("b2.7h1", Calc, x(grouped, "", ""), "?"),
        ("b2.7h2", Viewer, x(grouped, "", ""), not_grouped),
        ("b2.7h3", Calc, e(grouped), not_grouped),
        ("b2.7h4", Calc, format!("Length ( {} )", e(grouped)), "129"),
        (
            "b2.7h5",
            Calc,
            e("SELECT COUNT(*), t FROM fnd"),
            not_grouped,
        ),
        (
            "b2.7h6",
            Calc,
            e("SELECT  n,  t, COUNT(*) FROM fnd"),
            ng8.as_str(),
        ),
        (
            "b2.7h7",
            Calc,
            e("SELECT t, COUNT(*) FROM fnd HAVING n > 1"),
            ng7.as_str(),
        ),
        // The Data Viewer fails the whole expression, even inside `&`; a
        // script variable reads `[?]` (its Get(LastError) 0 is the script's).
        ("b2.7h8", Viewer, wrapped.clone(), not_grouped),
        ("b2.7h9", Calc, wrapped, "[?]"),
        // missing arguments
        (
            "b2.7i",
            Calc,
            x("SELECT t FROM fnd WHERE t = ?", "", ""),
            "",
        ),
        (
            "b2.7i0",
            Error,
            x("SELECT t FROM fnd WHERE t = ?", "", ""),
            "0",
        ),
        (
            "b2.7j",
            Calc,
            x("SELECT COUNT(*) FROM fnd WHERE ? IS NULL", "", ""),
            "50",
        ),
        (
            "b2.7k",
            Calc,
            x("SELECT COUNT(*) FROM fnd WHERE t = ?", "", ""),
            "0",
        ),
        (
            "b2.7l",
            Calc,
            x("SELECT COUNT(*) FROM fnd WHERE t IS NULL", "", ""),
            "7",
        ),
        (
            "b2.7m",
            Calc,
            xa("SELECT id FROM fnd WHERE id = ? AND t = ?", "", "", &["2"]),
            "",
        ),
        (
            "b2.7m0",
            Error,
            xa("SELECT id FROM fnd WHERE id = ? AND t = ?", "", "", &["2"]),
            "0",
        ),
        // ModCount (the spec's `sq2` is read as the file name, here `sql`)
        (
            "b2.7n",
            Calc,
            x(
                "SELECT TableName, TableId, BaseTableName, BaseFileName, ModCount FROM FileMaker_Tables",
                "|",
                "~",
            ),
            "C|1065090|fnd|sql|21~D|1065091|fnd|sql|21~fnd|1065089|fnd|sql|21",
        ),
        (
            "b2.7o",
            Calc,
            x(
                "SELECT FieldName, ModCount FROM FileMaker_Fields WHERE TableName = 'fnd'",
                "|",
                "~",
            ),
            "PrimaryKey|0~CreationTimestamp|0~CreatedBy|0~ModificationTimestamp|0~ModifiedBy|0~t|1~n|1~d|1~h|1~ts|1~id|1~g|1",
        ),
        // FileMaker_ValueLists
        (
            "b2.7p",
            Calc,
            x(
                "SELECT * FROM FileMaker_ValueLists WHERE ValueListName IN ('c1', 'e1', 'f1', 'r1')",
                "|",
                "~",
            ),
            "c1|2|Custom|0~e1|12|External|0~f1|1|Field|0~r1|9|Related|0",
        ),
        (
            "b2.7q",
            Calc,
            x(
                "SELECT ValueListName, ValueListId, Source, ModCount FROM FileMaker_ValueLists FETCH FIRST 5 ROWS ONLY",
                "|",
                "~",
            ),
            "c1|2|Custom|0~e1|12|External|0~f1|1|Field|0~r1|9|Related|0~v01|3|Custom|0",
        ),
        (
            "b2.7r",
            Calc,
            x("SELECT COUNT(*) FROM FileMaker_ValueLists", "", ""),
            "15",
        ),
        (
            "b2.7s",
            Calc,
            x(
                "SELECT COUNT(*) FROM FileMaker_Tables WHERE TableName = 'FileMaker_ValueLists'",
                "",
                "",
            ),
            "0",
        ),
        (
            "b2.7t",
            Calc,
            x(
                "SELECT COUNT(*) FROM FileMaker_Fields WHERE TableName = 'FileMaker_ValueLists'",
                "",
                "",
            ),
            "0",
        ),
        (
            "b2.7u",
            Calc,
            x("SELECT COUNT(*) FROM FileMaker_Tables", "", ""),
            "3",
        ),
    ];
    v.into_iter()
        .map(|(id, how, f, want)| (id, how, f, want.to_string()))
        .collect()
}

fn read(how: &Read, formula: &str, ctx: &mut Sql) -> String {
    match how {
        Read::Calc => evaluate(formula, loc(), ctx).text(loc()),
        Read::Error => evaluate(formula, loc(), ctx).error.to_string(),
        Read::Viewer => data_viewer(formula, loc(), ctx),
    }
}

fn run(spec: &str, all: Vec<Vector>) {
    let mut ctx = Sql::new();
    let mut failed = Vec::new();
    for (id, how, formula, want) in &all {
        let got = read(how, formula, &mut ctx);
        let ok = got == *want;
        println!(
            "{} {id}: {formula} → {got:?}",
            if ok { "ok  " } else { "FAIL" }
        );
        if !ok {
            failed.push(format!("{id}: want {want:?}, got {got:?}"));
        }
    }
    println!(
        "{spec}: {} / {} passed",
        all.len() - failed.len(),
        all.len()
    );
    assert!(failed.is_empty(), "{failed:#?}");
}

#[test]
fn cal41a_summary() {
    run("CAL-41a", cal41a());
}

#[test]
fn cal41b_summary() {
    run("CAL-41b", cal41b());
}

#[test]
fn cal41b_27_summary() {
    run("CAL-41b §2.7", cal41b_27());
}

/// Queries made to overflow the stack or never end: refused or answered.
#[test]
fn endless_queries() {
    // A debug build takes 12 MB for the longest chain, a release one 2 of
    // the 8 that calc gives.
    let run = || {
        let ctx = Sql::new();
        let one = |what: &str| {
            let q = format!("SELECT {what} FROM fnd WHERE id = 1");
            cal01::sql::execute(&q, "", "", &[], &ctx, loc())
        };
        for open in ["(", "NOT ", "- ", "1 + ("] {
            assert!(one(&open.repeat(50_000)).is_err(), "{open}");
        }
        assert_eq!(one(&vec!["1"; 1900].join("+")).unwrap(), "1900");
        assert!(one(&vec!["1"; 50_000].join("+")).is_err());
        assert_eq!(one("SPACE(1000000000000000000)").unwrap(), "");
        assert_eq!(one("SPACE(3) || 'x'").unwrap(), "   x");
        let _ = one("CAST('1e2000000000' AS NUMERIC)");
        let like = |s: &str, p: &str| {
            let q = format!("SELECT 1 FROM fnd WHERE id = 1 AND '{s}' LIKE '{p}'");
            cal01::sql::execute(&q, "", "", &[], &ctx, loc()).unwrap() == "1"
        };
        let a = "a".repeat(60);
        assert!(!like(&a, &format!("{}b", "%a".repeat(30))));
        assert!(like(&a, &"%a".repeat(30)));
        // CAL-D7 R4, R5: V04, V36 to V38, V40 to V42 on two records, one
        // of an empty text.
        let ids = |cond: &str, args: &[Value]| {
            let q = format!("SELECT id FROM fnd WHERE id IN (56, 57) AND {cond} ORDER BY id");
            cal01::sql::execute(&q, "", " ", args, &ctx, loc()).unwrap()
        };
        let text = |s: &str| [Value::Text(s.into())];
        for (cond, args, want) in [
            ("t NOT LIKE 'x%'", &text("")[..0], "56 57"),
            ("NOT (t LIKE 'x%')", &[], "56 57"),
            ("t NOT LIKE 'x'", &[], "57"),
            ("t NOT LIKE ''", &[], ""),
            ("t LIKE '%'", &[], "57"),
            ("t NOT LIKE ?", &text("x"), "56 57"),
            ("t NOT LIKE ?", &text(""), "56 57"),
            ("t NOT IN ('zz')", &[], "57"),
            ("t NOT IN ('zz', '')", &[], ""),
            ("t IN ('ab', '')", &[], "57"),
            ("t NOT IN (SELECT t FROM fnd WHERE id = 9999)", &[], "56 57"),
            ("t IN (SELECT t FROM fnd WHERE id = 9999)", &[], ""),
        ] {
            assert_eq!(ids(cond, args), want, "{cond}");
        }
        for (p, want) in [
            ("abcabd", true),
            ("%", true),
            ("a%d", true),
            ("%abd", true),
            ("%ab%", true),
            ("_b%_", true),
            ("abcabd%", true),
            ("%c", false),
            ("abcabd_", false),
            ("b%", false),
        ] {
            assert_eq!(like("abcabd", p), want, "{p}");
        }
    };
    let t = std::thread::Builder::new().stack_size(16 << 20).spawn(run);
    t.unwrap().join().unwrap();
}
