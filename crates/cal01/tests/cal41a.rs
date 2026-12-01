//! CAL-41a v1.0: `ExecuteSQL` / `ExecuteSQLe`. Every §3 vector (Q01–Q10)
//! and every §2 example, on the file `sql` (a copy of `des`): 50 records
//! of `fnd` with `t`, `n`, `d`, `ts` and the stored calculation `id`.
//! Records 1–33 are the FND-01 §3.1 data; 34–38 have an empty `t`, 39–50
//! the `t` values of FND-04 v1.1 (`ab`, `a@b`, …, `a b`), the other
//! fields empty: this matches every §2 count (50 records, 31 `n`, `SUM`
//! 1334 over 30 numbers, the empty group of 7, `a b` twice).
//! `cal41a_summary` prints them all (`--nocapture`).
#![allow(clippy::panic)]

use cal01::{Context, LocaleElements, MemoryContext, SqlTable, Value, data_viewer, evaluate};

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
        decimal: ',',
        month_first: false,
    };
    match cal02::text_to_number(s, &l) {
        Ok(Some(n)) => Value::number(n),
        _ => Value::Text(s.into()),
    }
}

/// `dd/mm/yyyy [hh:mm:ss]` as a date or timestamp.
fn temporal(s: &str, ts: bool) -> Value {
    if s.is_empty() {
        return Value::empty();
    }
    let (d, t) = s.split_once(' ').unwrap_or((s, "00:00:00"));
    let p: Vec<i64> = d.split('/').map(|x| x.parse().unwrap_or(0)).collect();
    let serial = cal15::cal::serial(p[2], p[1], p[0]);
    if !ts {
        return Value::Temporal(cal15::Value::Date { serial, sep: None });
    }
    let h: Vec<i128> = t.split(':').map(|x| x.parse().unwrap_or(0)).collect();
    let us =
        (i128::from(serial) - 1) * 86_400_000_000 + (h[0] * 3600 + h[1] * 60 + h[2]) * 1_000_000;
    Value::Temporal(cal15::Value::Timestamp(us, None))
}

/// FND-01 §3.1: (t, n, d, time of ts) for records 1–33.
const DATA: &[(&str, &str, &str, &str)] = &[
    ("", "", "", ""),
    ("Jean Dupont", "1", "15/01/2020", "08:30:00"),
    ("jean-pierre Martin", "2", "16/01/2020", "09:00:00"),
    ("Marie", "10", "01/02/2020", "12:00:00"),
    ("marié", "1,5", "29/02/2020", "23:59:59"),
    ("MARIE", "-3", "31/12/2019", "00:00:00"),
    ("Dupont & fils", "0", "01/01/2021", "13:45:30"),
    ("l'été", "100", "15/06/2021", "08:30:00"),
    ("abc123", "1000", "10/10/2022", "18:00:00"),
    ("123abc", "12,5", "05/05/2023", "07:05:05"),
    ("", "", "", ""),
    ("a b", "20", "15/01/2021", "10:00:00"),
    ("test*", "-0,5", "15/01/2022", "10:30:00"),
    ("x?y", "3", "01/03/2020", "11:00:00"),
    ("élève", "4", "02/03/2020", "11:30:00"),
    ("Eleve", "5", "03/03/2020", "12:30:00"),
    ("café crème", "6", "04/03/2020", "14:00:00"),
    ("the quick brown fox", "7", "05/03/2020", "15:00:00"),
    ("Straße", "8", "06/03/2020", "16:00:00"),
    ("strasse", "9", "07/03/2020", "17:00:00"),
    ("o'neil", "11", "08/03/2020", "18:00:00"),
    ("1,5", "1,50", "09/03/2020", "19:00:00"),
    ("12", "12", "10/03/2020", "20:00:00"),
    ("2", "2", "11/03/2020", "21:00:00"),
    ("10", "10", "12/03/2020", "22:00:00"),
    ("@home", "13", "13/03/2020", "06:00:00"),
    ("#1", "14", "14/03/2020", "05:00:00"),
    ("e-mail", "15", "15/03/2020", "04:00:00"),
    ("a\"b", "16", "16/03/2020", "03:00:00"),
    ("Dupontel", "17", "17/03/2020", "02:00:00"),
    ("jean", "18", "18/03/2020", "01:00:00"),
    ("  espaces  ", "19", "19/03/2020", "00:00:00"),
    ("x", "abc", "", ""),
];

/// FND-04 v1.1: the `t` of records 39–50 (34–38 are empty).
const MORE: &[&str] = &[
    "ab", "a@b", "a#b", "ac", "a@c", "a#c", "aa", "@b", "#b", "b", "a-b", "a b",
];

impl Sql {
    fn new() -> Self {
        let mut rows = Vec::new();
        for (i, (t, n, d, h)) in DATA.iter().enumerate() {
            let ts = if d.is_empty() {
                String::new()
            } else {
                format!("{d} {h}")
            };
            rows.push(vec![
                Value::Text((*t).into()),
                num(n),
                temporal(d, false),
                temporal(&ts, true),
                num(&(i + 1).to_string()),
            ]);
        }
        for i in 34..=50 {
            let t = if i < 39 { "" } else { MORE[i - 39] };
            rows.push(vec![
                Value::Text(t.into()),
                Value::Number(None),
                Value::empty(),
                Value::empty(),
                num(&i.to_string()),
            ]);
        }
        let col = |n: &str, t: &str| (n.to_string(), t.to_string());
        Sql {
            mem: MemoryContext {
                table: "fnd".into(),
                fields: vec![("fnd".into(), "t".into(), Value::empty())],
                ..MemoryContext::default()
            },
            table: SqlTable {
                columns: vec![
                    col("t", "Text"),
                    col("n", "Number"),
                    col("d", "Date"),
                    col("ts", "Timestamp"),
                    col("id", "Number"),
                ],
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

/// (id, how, formula, expected).
fn vectors() -> Vec<(&'static str, Read, String, &'static str)> {
    use Read::*;
    let x = |q: &str, fs: &str, rs: &str| sql("ExecuteSQL", q, fs, rs, &[]);
    let xa = |q: &str, fs: &str, rs: &str, a: &[&str]| sql("ExecuteSQL", q, fs, rs, a);
    let e = |q: &str| sql("ExecuteSQLe", q, "", "", &[]);
    vec![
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
        (
            "Q09",
            Calc,
            e("SELECT id FROM zz"),
            "? ERROR: FQL0002/(1:15): The table named \"zz\" does not exist.",
        ),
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
            "abc",
        ),
        (
            "2.3b",
            Calc,
            x("SELECT t FROM fnd WHERE id = 22", "", ""),
            "1,5",
        ),
        (
            "2.3c",
            Calc,
            x("SELECT n / 0 FROM fnd WHERE id = 2", "", ""),
            "",
        ),
        (
            "2.3d",
            Calc,
            x("SELECT t || '!' FROM fnd WHERE id = 1", "", ""),
            "!",
        ),
        (
            "2.3e",
            Calc,
            x(
                "SELECT n FROM fnd WHERE id IN (5, 13, 22) ORDER BY id",
                "",
                "~",
            ),
            "1.5~-.5~1.5",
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
                "SELECT n FROM fnd ORDER BY n DESC FETCH FIRST 3 ROWS ONLY",
                "",
                "~",
            ),
            "abc~1000~100",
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
            "50~49~48",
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
            "30",
        ),
        // §2.7
        (
            "2.7a",
            Calc,
            e("SELEC id FROM fnd"),
            "? ERROR: FQL0001/(1:1): There is an error in the syntax of the query.",
        ),
        ("2.7b", Error, x("SELEC id FROM fnd", "", ""), "8310"),
        ("2.7c", Error, x("SELECT id FROM zz", "", ""), "8309"),
        (
            "2.7d",
            Calc,
            e("SELECT zz FROM fnd"),
            "? ERROR: FQL0007/(1:7): The column named \"zz\" does not exist in any table in the column reference's scope.",
        ),
        ("2.7e", Error, x("SELECT zz FROM fnd", "", ""), "8309"),
        (
            "2.7f",
            Viewer,
            x("SELEC id FROM fnd", "", "") + " & \"+\"",
            "? ERROR: FQL0001/(1:1): There is an error in the syntax of the query.",
        ),
        (
            "2.7g",
            Calc,
            x("SELEC id FROM fnd", "", "") + " & \"+\"",
            "?+",
        ),
        (
            "2.7h",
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
        // §2.8 / out of scope (CAL-41b): our choice, the syntax error.
        (
            "2.8",
            Calc,
            e("SELECT c.g, f.id FROM fnd f JOIN C c ON c.g = f.id"),
            "? ERROR: FQL0001/(1:28): There is an error in the syntax of the query.",
        ),
        (
            "41b",
            Calc,
            e("SELECT UPPER(t) FROM fnd"),
            "? ERROR: FQL0001/(1:7): There is an error in the syntax of the query.",
        ),
    ]
}

fn read(how: &Read, formula: &str, ctx: &mut Sql) -> String {
    match how {
        Read::Calc => evaluate(formula, loc(), ctx).text(loc()),
        Read::Error => evaluate(formula, loc(), ctx).error.to_string(),
        Read::Viewer => data_viewer(formula, loc(), ctx),
    }
}

#[test]
fn cal41a_summary() {
    let mut ctx = Sql::new();
    let mut failed = Vec::new();
    let all = vectors();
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
        "CAL-41a: {} / {} passed",
        all.len() - failed.len(),
        all.len()
    );
    assert!(failed.is_empty(), "{failed:#?}");
}
