//! Import Records › ODBC Data Source (IO-05): the system's ODBC driver
//! manager (odbc32 on Windows, unixODBC elsewhere) with the `odbc`
//! feature. A query's result becomes rows for [`crate::import::import`]:
//! the column labels, then one row per result row, each value converted
//! by its column's type (§2.5, [`rows`]). Errors carry IO-05's codes:
//! [`fmstore::odbcimport::DSN_ERROR`] when the source cannot be opened,
//! [`fmstore::odbcimport::QUERY_ERROR`] when the driver rejects the query.

use calc::Value;
use fmp12::schema::{DataType, Locale};
use fmstore::odbcimport::number_text;
#[cfg(feature = "odbc")]
use fmstore::odbcimport::{DSN_ERROR, QUERY_ERROR};

/// Whether this build reads ODBC data sources (the `odbc` feature).
pub const AVAILABLE: bool = cfg!(feature = "odbc");

/// FileMaker's « ODBC client driver initialization failed », given when
/// this build has no ODBC (not in IO-05).
pub const NOT_IN_BUILD: u16 = 1400;

/// An error: its `Get ( LastError )` code and the driver's message.
pub type Failure = (u16, String);

/// A result column's type, as the driver reports it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Text,
    Integer,
    /// REAL, FLOAT, DOUBLE, DECIMAL, NUMERIC.
    Float,
    /// The driver's value as ISO text (`2024-01-15`, `13:45:30`,
    /// `2024-01-15 13:45:30`).
    Date,
    Time,
    Timestamp,
}

/// A query's result, one row at a time.
pub trait RowSource {
    /// Column labels and types.
    fn columns(&mut self) -> Result<Vec<(String, Kind)>, String>;
    /// The next row's values (`None` for NULL, or a value the driver could
    /// not convert), or `None` after the last.
    fn next_row(&mut self) -> Result<Option<Vec<Option<String>>>, String>;
}

/// Rows of a result (§2.5): the column labels, then the values: NULL
/// empty, numbers with the file's decimal separator, dates, times and
/// timestamps as `loc` stores them, text as it is (LF and tabs kept).
pub fn rows(src: &mut dyn RowSource, loc: &Locale) -> Result<Vec<Vec<String>>, String> {
    let cols = src.columns()?;
    let mut out = vec![cols.iter().map(|c| c.0.clone()).collect::<Vec<_>>()];
    while let Some(r) = src.next_row()? {
        out.push(
            r.into_iter()
                .zip(&cols)
                .map(|(v, (_, k))| {
                    let v = v.unwrap_or_default();
                    match k {
                        Kind::Text => v,
                        Kind::Integer => number_text(&v, false, loc.decimal),
                        Kind::Float => number_text(&v, true, loc.decimal),
                        Kind::Date => iso(&v, DataType::Date, loc).unwrap_or_default(),
                        Kind::Time => iso(&v, DataType::Time, loc).unwrap_or_default(),
                        Kind::Timestamp => iso(&v, DataType::Timestamp, loc).unwrap_or_default(),
                    }
                })
                .collect(),
        );
    }
    Ok(out)
}

/// A text value going into a date, time or timestamp field (§2.5): read
/// as typed entry, the ISO form or the file's; kept as it is otherwise.
pub fn entry(v: &str, dt: DataType, loc: &Locale) -> String {
    if v.is_empty() {
        return String::new();
    }
    iso(v, dt, loc)
        .or_else(|| match crate::typed_in(v, dt, loc) {
            Value::Text(_) | Value::Shown { .. } => None,
            x => Some(crate::stored_text(&x, loc)),
        })
        .unwrap_or_else(|| v.to_string())
}

/// An ISO date, time or timestamp in `loc`'s stored form.
fn iso(v: &str, dt: DataType, loc: &Locale) -> Option<String> {
    let (date, rest) = match dt {
        DataType::Time => ("", v),
        _ => v.split_once(' ').unwrap_or((v, "")),
    };
    let us = if date.is_empty() {
        rest.to_string()
    } else {
        let mut p = date.splitn(3, '-');
        let (y, m, d) = (p.next()?, p.next()?, p.next()?);
        if y.len() != 4
            || [y, m, d]
                .iter()
                .any(|x| !x.bytes().all(|b| b.is_ascii_digit()))
        {
            return None;
        }
        format!("{m}/{d}/{y} {rest}").trim_end().to_string()
    };
    match crate::typed(&us, dt) {
        Value::Text(_) => None,
        x => Some(crate::stored_text(&x, loc)),
    }
}

/// The driver manager's data sources (user and system DSNs): name and
/// driver.
#[cfg(feature = "odbc")]
pub fn data_sources() -> Result<Vec<(String, String)>, String> {
    let env = odbc_api::Environment::new().map_err(|e| e.to_string())?;
    Ok(env
        .data_sources()
        .map_err(|e| e.to_string())?
        .into_iter()
        .map(|d| (d.server_name, d.driver))
        .collect())
}

#[cfg(not(feature = "odbc"))]
pub fn data_sources() -> Result<Vec<(String, String)>, String> {
    Err(UNAVAILABLE.into())
}

#[cfg(not(feature = "odbc"))]
const UNAVAILABLE: &str = "ODBC is not available in this build";

/// The source's tables, each with its columns in alphabetical order
/// (the query builder's lists, §2.3).
#[cfg(feature = "odbc")]
pub fn catalog(
    dsn: &str,
    user: &str,
    password: &str,
) -> Result<Vec<(String, Vec<String>)>, Failure> {
    use odbc_api::{ConnectionOptions, Environment};
    let q = |e: odbc_api::Error| (QUERY_ERROR, e.to_string());
    let env = Environment::new().map_err(|e| (DSN_ERROR, e.to_string()))?;
    let conn = env
        .connect(dsn, user, password, ConnectionOptions::default())
        .map_err(|e| (DSN_ERROR, e.to_string()))?;
    let text = |v: &odbc_api::parameter::VarCharArray<255>| {
        v.as_str().ok().flatten().unwrap_or("").to_string()
    };
    let mut tables: Vec<(String, Vec<String>)> = Vec::new();
    for t in conn.tables("", "", "", "TABLE,VIEW").map_err(q)? {
        tables.push((text(&t.map_err(q)?.table), Vec::new()));
    }
    for (name, cols) in &mut tables {
        for c in conn.columns("", "", name, "").map_err(q)? {
            cols.push(text(&c.map_err(q)?.column_name));
        }
        cols.sort_by_key(|c| c.to_lowercase());
    }
    Ok(tables)
}

#[cfg(not(feature = "odbc"))]
pub fn catalog(
    _dsn: &str,
    _user: &str,
    _password: &str,
) -> Result<Vec<(String, Vec<String>)>, Failure> {
    Err((NOT_IN_BUILD, UNAVAILABLE.into()))
}

/// Runs `sql` as typed on the data source `dsn` and returns its rows
/// ([`rows`]). The password is only passed to the driver.
#[cfg(feature = "odbc")]
pub fn query(
    dsn: &str,
    user: &str,
    password: &str,
    sql: &str,
    loc: &Locale,
) -> Result<Vec<Vec<String>>, Failure> {
    use odbc_api::{ConnectionOptions, Cursor, Environment, Nullable, sys};
    let env = Environment::new().map_err(|e| (DSN_ERROR, e.to_string()))?;
    let conn = env
        .connect(dsn, user, password, ConnectionOptions::default())
        .map_err(|e| (DSN_ERROR, e.to_string()))?;
    let q = |e: odbc_api::Error| (QUERY_ERROR, e.to_string());
    let Some(cursor) = conn.execute(sql, (), None).map_err(q)? else {
        return Ok(Vec::new());
    };
    struct Src<C> {
        cursor: C,
        kinds: Vec<Kind>,
    }
    impl<C: Cursor> RowSource for Src<C> {
        fn columns(&mut self) -> Result<Vec<(String, Kind)>, String> {
            use odbc_api::DataType as D;
            let e = |e: odbc_api::Error| e.to_string();
            let names: Vec<String> = self
                .cursor
                .column_names()
                .map_err(e)?
                .collect::<Result<_, _>>()
                .map_err(e)?;
            let mut cols = Vec::new();
            for (i, n) in names.into_iter().enumerate() {
                let k = match self.cursor.col_data_type(i as u16 + 1).map_err(e)? {
                    D::Date => Kind::Date,
                    D::Time { .. } => Kind::Time,
                    D::Timestamp { .. } => Kind::Timestamp,
                    D::Integer | D::SmallInt | D::BigInt | D::TinyInt => Kind::Integer,
                    D::Float { .. }
                    | D::Real
                    | D::Double
                    | D::Numeric { .. }
                    | D::Decimal { .. } => Kind::Float,
                    _ => Kind::Text,
                };
                cols.push((n, k));
            }
            self.kinds = cols.iter().map(|c| c.1).collect();
            Ok(cols)
        }
        // ponytail: one SQLGetData per value; bind column buffers if large
        // imports are slow.
        fn next_row(&mut self) -> Result<Option<Vec<Option<String>>>, String> {
            let e = |e: odbc_api::Error| e.to_string();
            let Some(mut row) = self.cursor.next_row().map_err(e)? else {
                return Ok(None);
            };
            let mut buf = Vec::new();
            let mut out = Vec::new();
            for (i, k) in self.kinds.iter().enumerate() {
                let c = i as u16 + 1;
                // Dates, times and timestamps as the driver reads them; a
                // value it cannot read is empty, not an error (§2.5).
                let v = match k {
                    Kind::Date => {
                        let mut d = Nullable::<sys::Date>::null();
                        row.get_data(c, &mut d)
                            .ok()
                            .and_then(|_| d.into_opt())
                            .map(|d| format!("{:04}-{:02}-{:02}", d.year, d.month, d.day))
                    }
                    Kind::Time => {
                        let mut t = Nullable::<sys::Time>::null();
                        row.get_data(c, &mut t)
                            .ok()
                            .and_then(|_| t.into_opt())
                            .map(|t| format!("{:02}:{:02}:{:02}", t.hour, t.minute, t.second))
                    }
                    Kind::Timestamp => {
                        let mut t = Nullable::<sys::Timestamp>::null();
                        row.get_data(c, &mut t)
                            .ok()
                            .and_then(|_| t.into_opt())
                            .map(|t| {
                                format!(
                                    "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
                                    t.year, t.month, t.day, t.hour, t.minute, t.second
                                )
                            })
                    }
                    _ => row
                        .get_wide_text(c, &mut buf)
                        .map_err(e)?
                        .then(|| String::from_utf16_lossy(&buf)),
                };
                out.push(v);
            }
            Ok(Some(out))
        }
    }
    rows(
        &mut Src {
            cursor,
            kinds: Vec::new(),
        },
        loc,
    )
    .map_err(|m| (QUERY_ERROR, m))
}

#[cfg(not(feature = "odbc"))]
pub fn query(
    _dsn: &str,
    _user: &str,
    _password: &str,
    _sql: &str,
    _loc: &Locale,
) -> Result<Vec<Vec<String>>, Failure> {
    Err((NOT_IN_BUILD, UNAVAILABLE.into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A result with IO-05 §3's `clients` columns.
    struct Fake(Vec<(String, Kind)>, Vec<Vec<Option<String>>>);

    impl RowSource for Fake {
        fn columns(&mut self) -> Result<Vec<(String, Kind)>, String> {
            Ok(self.0.clone())
        }
        fn next_row(&mut self) -> Result<Option<Vec<Option<String>>>, String> {
            Ok((!self.1.is_empty()).then(|| self.1.remove(0)))
        }
    }

    fn french() -> Locale {
        Locale {
            language: 24,
            decimal: ',',
            date_order: fmp12::schema::DateOrder::Dmy,
            am: String::new(),
            pm: String::new(),
            ..Locale::default()
        }
    }

    fn s(v: &str) -> Option<String> {
        Some(v.to_string())
    }

    /// I01: typed columns as the SQLite3 driver gives them (an invalid
    /// date, time or timestamp is NULL; `01/02/2024` read month first).
    #[test]
    fn typed_columns() {
        let cols = [
            ("t", Kind::Text),
            ("n", Kind::Float),
            ("d", Kind::Date),
            ("h", Kind::Time),
            ("ts", Kind::Timestamp),
        ];
        let cols = cols.map(|(n, k)| (n.to_string(), k)).to_vec();
        let row = |t, n, d, h, ts| vec![s(t), n, d, h, ts];
        let mut src = Fake(
            cols,
            vec![
                row(
                    "Alpha",
                    s("1.5"),
                    s("2024-01-15"),
                    s("13:45:30"),
                    s("2024-01-15 13:45:30"),
                ),
                row(
                    "Bêta",
                    s("-3.0"),
                    s("1999-12-31"),
                    s("00:00:00"),
                    s("1999-12-31 23:59:59"),
                ),
                row("Gamma", None, None, None, None),
                row("Delta", s("123456789012.25"), None, None, None),
                row(
                    "",
                    s("0.1"),
                    s("2024-01-02"),
                    s("01:02:03"),
                    s("2024-01-15 13:45:30"),
                ),
            ],
        );
        let r = rows(&mut src, &french()).unwrap();
        assert_eq!(r[0], ["t", "n", "d", "h", "ts"]);
        let col = |i: usize| r[1..].iter().map(|x| x[i].as_str()).collect::<Vec<_>>();
        assert_eq!(col(1), ["1,5", "-3,0", "", "123456789012,25", "0,1"]);
        assert_eq!(col(2), ["15/01/2024", "31/12/1999", "", "", "02/01/2024"]);
        assert_eq!(col(3), ["13:45:30", "00:00:00", "", "", "01:02:03"]);
        assert_eq!(
            col(4),
            [
                "15/01/2024 13:45:30",
                "31/12/1999 23:59:59",
                "",
                "",
                "15/01/2024 13:45:30"
            ]
        );
    }

    /// I02: text columns into date, time and timestamp fields; an
    /// INTEGER stays exact; LF and tabs are kept.
    #[test]
    fn text_columns() {
        let loc = french();
        let mut src = Fake(
            vec![("t".into(), Kind::Text), ("n".into(), Kind::Integer)],
            vec![
                vec![s("ligne1\nligne2"), s("9007199254740993")],
                vec![s("tab\there"), s("-7")],
            ],
        );
        let r = rows(&mut src, &loc).unwrap();
        assert_eq!(r[1], ["ligne1\nligne2", "9007199254740993"]);
        assert_eq!(r[2], ["tab\there", "-7"]);
        let d = |v: &str| entry(v, DataType::Date, &loc);
        assert_eq!(d("2024-01-15"), "15/01/2024");
        assert_eq!(d("01/02/2024"), "01/02/2024");
        assert_eq!(d("2024-02-30"), "2024-02-30");
        assert_eq!(entry("13:45:30", DataType::Time, &loc), "13:45:30");
        let ts = |v: &str| entry(v, DataType::Timestamp, &loc);
        assert_eq!(ts("2024-01-15 13:45:30"), "15/01/2024 13:45:30");
        assert_eq!(ts("x"), "x");
        assert_eq!(ts("2024-01-15T13:45:30"), "2024-01-15T13:45:30");
        assert_eq!(ts(""), "");
    }

    /// Rows of a result imported by matching names: ISO text read into a
    /// date field, LF kept; a result with no row leaves the found set
    /// empty (I08).
    #[test]
    fn imported() {
        use crate::import::{Mapping, Options, import};
        use crate::tests::{BORN, NOTE, T, sample};
        let mut db = sample();
        let opts = Options {
            first_row_names: true,
            mapping: Mapping::ByName,
            odbc: true,
            ..Default::default()
        };
        let rows = vec![
            vec!["Born".to_string(), "Note".into()],
            vec!["2024-01-15".into(), "a\nb".into()],
        ];
        let r = import(&mut db, T, &[], rows, &opts).unwrap();
        let rec = &db.table(T).unwrap().records[r.found[0]].values;
        assert_eq!(rec[&BORN], "1/15/2024");
        assert_eq!(rec[&NOTE], "a\nb");
        let none = vec![vec!["Born".to_string()]];
        assert!(
            import(&mut db, T, &[0], none, &opts)
                .unwrap()
                .found
                .is_empty()
        );
    }

    /// A real data source: `BASECRAFT_ODBC_DSN` (and optionally
    /// `BASECRAFT_ODBC_SQL`) set to one on this machine.
    #[cfg(feature = "odbc")]
    #[test]
    #[ignore = "needs an ODBC data source (BASECRAFT_ODBC_DSN)"]
    fn real_data_source() {
        let dsn = std::env::var("BASECRAFT_ODBC_DSN").unwrap();
        let sql = std::env::var("BASECRAFT_ODBC_SQL").unwrap_or("SELECT 1 AS one".into());
        let dsns = data_sources().unwrap();
        assert!(dsns.iter().any(|d| d.0 == dsn), "{dsns:?}");
        let rows = query(&dsn, "", "", &sql, &Locale::default()).unwrap();
        assert!(!rows.is_empty());
        assert!(catalog(&dsn, "", "").is_ok());
        // I09, I07.
        let nope = query("NOPE-BASECRAFT", "", "", &sql, &Locale::default());
        assert_eq!(nope.unwrap_err().0, DSN_ERROR);
        let bad = query(&dsn, "", "", "SELECT FROM WHERE", &Locale::default());
        assert_eq!(bad.unwrap_err().0, QUERY_ERROR);
    }

    /// I09 needs no data source: a DSN that does not exist is 802.
    #[cfg(feature = "odbc")]
    #[test]
    fn missing_dsn() {
        let r = query(
            "BASECRAFT-NO-SUCH-DSN",
            "",
            "",
            "SELECT 1",
            &Locale::default(),
        );
        assert_eq!(r.unwrap_err().0, DSN_ERROR);
    }
}
