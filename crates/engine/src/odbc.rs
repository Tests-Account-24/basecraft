//! Import Records › ODBC Data Source: the rows an SQL query returns,
//! read through the system's ODBC driver manager (odbc32 on Windows,
//! unixODBC elsewhere) with the `odbc` feature, as rows for
//! [`crate::import::import`]: a row of column names, then one row per
//! result row.

use calc::Value;
use fmp12::schema::{DataType, Locale};

/// Whether this build reads ODBC data sources (the `odbc` feature).
pub const AVAILABLE: bool = cfg!(feature = "odbc");

/// A query's result, one row at a time.
pub trait RowSource {
    /// Column names, with the column's type when it is a date, time or
    /// timestamp (ODBC gives those as ISO text).
    fn columns(&mut self) -> Result<Vec<(String, Option<DataType>)>, String>;
    /// The next row's values (`None` for NULL), or `None` after the last.
    fn next_row(&mut self) -> Result<Option<Vec<Option<String>>>, String>;
}

/// Rows of a result: the column names, then the values, NULL as empty and
/// ISO dates (`2024-05-01`, `2024-05-01 13:45:00`) as `loc` stores them.
pub fn rows(src: &mut dyn RowSource, loc: &Locale) -> Result<Vec<Vec<String>>, String> {
    let cols = src.columns()?;
    let mut out = vec![cols.iter().map(|c| c.0.clone()).collect::<Vec<_>>()];
    while let Some(r) = src.next_row()? {
        out.push(
            r.into_iter()
                .zip(&cols)
                .map(|(v, (_, dt))| {
                    let v = v.unwrap_or_default();
                    match dt {
                        Some(dt) => iso(&v, *dt, loc).unwrap_or(v),
                        None => v,
                    }
                })
                .collect(),
        );
    }
    Ok(out)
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
        format!("{m}/{d}/{y} {rest}").trim_end().to_string()
    };
    match crate::typed(&us, dt) {
        Value::Text(_) => None,
        x => Some(crate::stored_text(&x, loc)),
    }
}

/// The driver manager's data sources (user and system DSNs).
#[cfg(feature = "odbc")]
pub fn data_sources() -> Result<Vec<String>, String> {
    let env = odbc_api::Environment::new().map_err(|e| e.to_string())?;
    Ok(env
        .data_sources()
        .map_err(|e| e.to_string())?
        .into_iter()
        .map(|d| d.server_name)
        .collect())
}

#[cfg(not(feature = "odbc"))]
pub fn data_sources() -> Result<Vec<String>, String> {
    Err(UNAVAILABLE.into())
}

#[cfg(not(feature = "odbc"))]
const UNAVAILABLE: &str = "ODBC is not available in this build";

/// Runs `sql` on the data source `dsn` and returns its rows ([`rows`]).
/// The password is only passed to the driver.
#[cfg(feature = "odbc")]
pub fn query(
    dsn: &str,
    user: &str,
    password: &str,
    sql: &str,
    loc: &Locale,
) -> Result<Vec<Vec<String>>, String> {
    use odbc_api::{ConnectionOptions, Cursor, Environment};
    let e = |e: odbc_api::Error| e.to_string();
    let env = Environment::new().map_err(e)?;
    let conn = env
        .connect(dsn, user, password, ConnectionOptions::default())
        .map_err(e)?;
    let Some(cursor) = conn.execute(sql, (), None).map_err(e)? else {
        return Ok(Vec::new());
    };
    struct Src<C>(C);
    impl<C: Cursor> RowSource for Src<C> {
        fn columns(&mut self) -> Result<Vec<(String, Option<DataType>)>, String> {
            use odbc_api::DataType as D;
            let e = |e: odbc_api::Error| e.to_string();
            let names: Vec<String> = self
                .0
                .column_names()
                .map_err(e)?
                .collect::<Result<_, _>>()
                .map_err(e)?;
            let mut cols = Vec::new();
            for (i, n) in names.into_iter().enumerate() {
                let dt = match self.0.col_data_type(i as u16 + 1).map_err(e)? {
                    D::Date => Some(DataType::Date),
                    D::Time { .. } => Some(DataType::Time),
                    D::Timestamp { .. } => Some(DataType::Timestamp),
                    _ => None,
                };
                cols.push((n, dt));
            }
            Ok(cols)
        }
        // ponytail: one SQLGetData per value; bind column buffers if large
        // imports are slow.
        fn next_row(&mut self) -> Result<Option<Vec<Option<String>>>, String> {
            let e = |e: odbc_api::Error| e.to_string();
            let n = self.0.num_result_cols().map_err(e)?;
            let Some(mut row) = self.0.next_row().map_err(e)? else {
                return Ok(None);
            };
            let mut buf = Vec::new();
            let mut out = Vec::new();
            for c in 1..=n.max(0) as u16 {
                let v = row.get_wide_text(c, &mut buf).map_err(e)?;
                out.push(v.then(|| String::from_utf16_lossy(&buf)));
            }
            Ok(Some(out))
        }
    }
    rows(&mut Src(cursor), loc)
}

#[cfg(not(feature = "odbc"))]
pub fn query(
    _dsn: &str,
    _user: &str,
    _password: &str,
    _sql: &str,
    _loc: &Locale,
) -> Result<Vec<Vec<String>>, String> {
    Err(UNAVAILABLE.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fake(Vec<Vec<Option<String>>>);

    impl RowSource for Fake {
        fn columns(&mut self) -> Result<Vec<(String, Option<DataType>)>, String> {
            Ok(vec![
                ("Name".into(), None),
                ("Born".into(), Some(DataType::Date)),
                ("Seen".into(), Some(DataType::Timestamp)),
                ("At".into(), Some(DataType::Time)),
            ])
        }
        fn next_row(&mut self) -> Result<Option<Vec<Option<String>>>, String> {
            Ok((!self.0.is_empty()).then(|| self.0.remove(0)))
        }
    }

    #[test]
    fn rows_from_a_result() {
        let s = |v: &str| Some(v.to_string());
        let mut src = Fake(vec![
            vec![
                s("Ann"),
                s("1990-05-01"),
                s("2024-01-31 13:45:00"),
                s("08:30:00"),
            ],
            vec![None, None, s("not a date"), None],
        ]);
        let rows = rows(&mut src, &Locale::default()).unwrap();
        assert_eq!(rows[0], ["Name", "Born", "Seen", "At"]);
        assert_eq!(rows[1][0], "Ann");
        assert_eq!(rows[1][1], "5/1/1990");
        // LAY-03 v1.10 V56: stored in the produced form (LOC-01: `:SS` omitted when 0).
        assert_eq!(rows[1][2], "1/31/2024 1:45 PM");
        // v1.11 V58, V60: a time keeps its seconds, with no AM/PM text.
        assert_eq!(rows[1][3], "8:30:00");
        assert_eq!(rows[2], ["", "", "not a date", ""]);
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
        assert!(dsns.contains(&dsn), "{dsns:?}");
        let rows = query(&dsn, "", "", &sql, &Locale::default()).unwrap();
        assert!(!rows.is_empty());
    }
}
