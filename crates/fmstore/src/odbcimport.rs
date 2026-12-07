//! IO-05 v1.0: Import Records from an ODBC data source, the parts that
//! need no driver.
//!
//! - [`DSN_ERROR`], [`QUERY_ERROR`]: the step's error codes (§2.6);
//! - [`number_text`]: a numeric column's value as field text (§2.5);
//! - the SQL query builder's text (§2.3): [`add_column`],
//!   [`condition`], [`add_condition`], [`order_by`];
//! - [`OdbcStep`]: the step's clipboard XML (§2.6), both ways;
//!   [`literal`] / [`unliteral`] for its credentials, kept as
//!   calculation text; [`shown_query`] for the step's line.
//!
//! Choices, each 🔸 or silent in the spec:
//! - the builder's lines are joined with LF; any of CR LF, CR or LF is
//!   read as a line break;
//! - [`order_by`] replaces an `ORDER BY` line already there (the tab
//!   holds the whole sort list);
//! - a text value's own `'` is doubled, a calculation literal's `"` and
//!   `\` get a `\`;
//! - *finit par*, *non vide*, *NOT* and *Décroissant* were not observed:
//!   not here;
//! - [`shown_query`] keeps the observed 33 characters.

use crate::pdfsteps::{Node, parse_xml};
use crate::textio::xml_escape;

/// `Get ( LastError )` when the data source cannot be opened (I09).
pub const DSN_ERROR: u16 = 802;
/// `Get ( LastError )` when the driver rejects the query (I07).
pub const QUERY_ERROR: u16 = 1408;

/// A numeric column's value (the driver's decimal text) as field text:
/// the file's decimal separator; an integral value of a floating column
/// keeps `,0` (§2.5: `1,5`, `-3,0`, `9007199254740993`).
pub fn number_text(driver: &str, float: bool, decimal: char) -> String {
    let t = driver.trim();
    let mut s = t.replace('.', &decimal.to_string());
    let integral = t.trim_start_matches('-');
    if float && !integral.is_empty() && integral.bytes().all(|b| b.is_ascii_digit()) {
        s.push(decimal);
        s.push('0');
    }
    s
}

// ------------------------------------------------------------ §2.3

fn lines(q: &str) -> Vec<String> {
    let q = q.replace("\r\n", "\n").replace('\r', "\n");
    q.lines()
        .filter(|l| !l.trim().is_empty())
        .map(str::to_string)
        .collect()
}

fn starts(l: &str, kw: &str) -> bool {
    l.get(..kw.len())
        .is_some_and(|h| h.eq_ignore_ascii_case(kw))
}

fn quoted(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

/// `"table"."column"`.
pub fn column(table: &str, col: &str) -> String {
    format!("{}.{}", quoted(table), quoted(col))
}

/// *SELECT* tab, *Insérer dans la requête SQL*: the column added to the
/// select list, its table to `FROM` when it is not there (no join).
pub fn add_column(query: &str, table: &str, col: &str) -> String {
    let mut ls = lines(query);
    let c = column(table, col);
    let at = match ls.iter().position(|l| starts(l, "SELECT ")) {
        Some(i) => {
            ls[i] = format!("{}, {c}", ls[i]);
            i
        }
        None => {
            ls.insert(0, format!("SELECT {c}"));
            0
        }
    };
    let t = quoted(table);
    match ls.iter().position(|l| starts(l, "FROM ")) {
        Some(j) if ls[j][5..].split(',').any(|x| x.trim() == t) => {}
        Some(j) => ls[j] = format!("{}, {t}", ls[j]),
        None => ls.insert(at + 1, format!("FROM {t}")),
    }
    ls.join("\n")
}

/// *WHERE* tab operators that were observed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Op {
    Eq,
    Ne,
    Lt,
    Gt,
    Le,
    Ge,
    /// *contient*.
    Contains,
    /// *commence par*.
    BeginsWith,
    /// *entre*.
    Between,
    /// *vide*.
    Empty,
}

/// The operand: a column (`"t"."c"`, from [`column`]) or typed values
/// (the second one for *entre*).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Operand {
    Column(String),
    Values(String, String),
}

/// A value: a number as typed, a text in single quotes.
fn value(v: &str) -> String {
    match v.trim().parse::<f64>() {
        Ok(_) => v.trim().to_string(),
        Err(_) => format!("'{}'", v.replace('\'', "''")),
    }
}

/// A condition's text (§2.3's table).
pub fn condition(lhs: &str, op: Op, rhs: &Operand) -> String {
    let (raw, a, b) = match rhs {
        Operand::Column(c) => (c.as_str(), c.clone(), String::new()),
        Operand::Values(a, b) => (a.as_str(), value(a), value(b)),
    };
    let text = |pattern: String| format!("'{}'", pattern.replace('\'', "''"));
    match op {
        Op::Eq => format!("{lhs} = {a}"),
        Op::Ne => format!("{lhs} <> {a}"),
        Op::Lt => format!("{lhs} < {a}"),
        Op::Gt => format!("{lhs} > {a}"),
        Op::Le => format!("{lhs} <= {a}"),
        Op::Ge => format!("{lhs} >= {a}"),
        Op::Contains => format!("{lhs} LIKE {}", text(format!("%{raw}%"))),
        Op::BeginsWith => format!("{lhs} LIKE {}", text(format!("{raw}%"))),
        Op::Between => format!("{lhs} BETWEEN {a} AND {b}"),
        Op::Empty => format!("{lhs} IS NULL"),
    }
}

/// The condition inserted: `WHERE …` for the first, then a line of three
/// spaces and `joiner` (`AND`); before an `ORDER BY`.
pub fn add_condition(query: &str, cond: &str, joiner: &str) -> String {
    let mut ls = lines(query);
    let end = ls
        .iter()
        .position(|l| starts(l, "ORDER BY"))
        .unwrap_or(ls.len());
    let line = match ls[..end].iter().any(|l| starts(l, "WHERE ")) {
        true => format!("   {joiner} {cond}"),
        false => format!("WHERE {cond}"),
    };
    ls.insert(end, line);
    ls.join("\n")
}

/// *ORDER BY* tab: the line `ORDER BY` + `cols` (from [`column`]).
pub fn order_by(query: &str, cols: &[String]) -> String {
    let mut ls = lines(query);
    ls.retain(|l| !starts(l, "ORDER BY"));
    if !cols.is_empty() {
        ls.push(format!("ORDER BY {}", cols.join(", ")));
    }
    ls.join("\n")
}

// ------------------------------------------------------------ §2.6

/// A typed user name or password as the step keeps it: a calculation
/// literal (`u1` → `"u1"`).
pub fn literal(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

/// The text of a calculation that is one literal (`"u1"` → `u1`); other
/// text as it is.
pub fn unliteral(calc: &str) -> String {
    let t = calc.trim();
    match t.strip_prefix('"').and_then(|r| r.strip_suffix('"')) {
        Some(inner) if t.len() >= 2 => inner.replace("\\\"", "\"").replace("\\\\", "\\"),
        _ => calc.to_string(),
    }
}

/// The query in the step's line: its first 33 characters then `…`.
pub fn shown_query(q: &str) -> String {
    match q.char_indices().nth(33) {
        Some((i, _)) => format!("{}…", &q[..i]),
        None => q.to_string(),
    }
}

/// A target field of `<TargetFields>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub options: u32,
    /// `Import`, `DoNotImport`…
    pub map: String,
    pub id: u32,
    pub name: String,
}

/// Import Records with an ODBC source, as copied (§2.6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OdbcStep {
    pub enabled: bool,
    pub no_interact: bool,
    pub collapsed: bool,
    pub restore: bool,
    pub verify_ssl: bool,
    pub dsn: String,
    /// Calculation text ([`literal`]).
    pub user: String,
    /// Calculation text, in clear.
    pub password: String,
    pub query: String,
    /// `<ImportOptions>`: `CharacterSet` (`Windows`), `method` (`Add`).
    pub charset: String,
    pub method: String,
    pub keep_original: bool,
    pub preserve_container: bool,
    pub match_names: bool,
    pub auto_enter: bool,
    pub split_repetitions: bool,
    /// `<Table id= name=>`.
    pub table: (u32, String),
    pub targets: Vec<Target>,
}

fn tf(b: bool) -> &'static str {
    if b { "True" } else { "False" }
}

impl OdbcStep {
    pub fn to_xml(&self) -> String {
        let st = |n: &str, b: bool| format!("<{n} state=\"{}\"/>", tf(b));
        let e = xml_escape;
        let mut x = format!(
            "<Step enable=\"{}\" id=\"35\" name=\"Importer enregistrements\">",
            tf(self.enabled)
        );
        x += &st("NoInteract", self.no_interact);
        x += &st("DisableStepCollapsed", self.collapsed);
        x += &st("Restore", self.restore);
        x += &st("VerifySSLCertificates", self.verify_ssl);
        x += "<DataSourceType value=\"ODBCSource\"/>";
        x += &format!(
            "<Profile QueryType=\"Query\" flags=\"1600\" password=\"{}\" UserName=\"{}\" dsn=\"{}\" FieldDelimiter=\"&#09;\" IsPredefined=\"-1\" FieldNameRow=\"0\" DataType=\"ODBC\"><Query>{}</Query></Profile>",
            e(&self.password),
            e(&self.user),
            e(&self.dsn),
            e(&self.query)
        );
        x += &format!(
            "<ImportOptions CharacterSet=\"{}\" KeepOriginalData=\"{}\" PreserveContainer=\"{}\" MatchFieldNames=\"{}\" AutoEnter=\"{}\" SplitRepetitions=\"{}\" method=\"{}\"/>",
            e(&self.charset),
            tf(self.keep_original),
            tf(self.preserve_container),
            tf(self.match_names),
            tf(self.auto_enter),
            tf(self.split_repetitions),
            e(&self.method)
        );
        x += &format!(
            "<Table id=\"{}\" name=\"{}\"/><TargetFields>",
            self.table.0,
            e(&self.table.1)
        );
        for t in &self.targets {
            x += &format!(
                "<Field FieldOptions=\"{}\" map=\"{}\" id=\"{}\" name=\"{}\"/>",
                t.options,
                e(&t.map),
                t.id,
                e(&t.name)
            );
        }
        x + "</TargetFields></Step>"
    }

    /// The first step 35 of `xml` with an ODBC source.
    pub fn from_xml(xml: &str) -> Option<Self> {
        let root = parse_xml(xml)?;
        let st = find_step(&root)?;
        let on = |n: &Node, k: &str| n.attr(k) == Some("True");
        let state = |k: &str| st.child(k).is_some_and(|n| on(n, "state"));
        let p = st.child("Profile")?;
        let a = |n: &Node, k: &str| n.attr(k).unwrap_or("").to_string();
        let o = st.child("ImportOptions");
        let ob = |k: &str| o.is_some_and(|o| on(o, k));
        let table = st.child("Table");
        Some(Self {
            enabled: st.attr("enable") != Some("False"),
            no_interact: state("NoInteract"),
            collapsed: state("DisableStepCollapsed"),
            restore: state("Restore"),
            verify_ssl: state("VerifySSLCertificates"),
            dsn: a(p, "dsn"),
            user: a(p, "UserName"),
            password: a(p, "password"),
            query: p.child("Query").map_or(String::new(), |q| q.text.clone()),
            charset: o.map_or(String::new(), |o| a(o, "CharacterSet")),
            method: o.map_or(String::new(), |o| a(o, "method")),
            keep_original: ob("KeepOriginalData"),
            preserve_container: ob("PreserveContainer"),
            match_names: ob("MatchFieldNames"),
            auto_enter: ob("AutoEnter"),
            split_repetitions: ob("SplitRepetitions"),
            table: table.map_or((0, String::new()), |t| {
                (a(t, "id").parse().unwrap_or(0), a(t, "name"))
            }),
            targets: st.child("TargetFields").map_or(Vec::new(), |t| {
                t.kids("Field")
                    .map(|f| Target {
                        options: a(f, "FieldOptions").parse().unwrap_or(0),
                        map: a(f, "map"),
                        id: a(f, "id").parse().unwrap_or(0),
                        name: a(f, "name"),
                    })
                    .collect()
            }),
        })
    }
}

fn find_step(n: &Node) -> Option<&Node> {
    n.find_where("Step", &|s| {
        s.attr("id") == Some("35")
            && s.child("DataSourceType").and_then(|d| d.attr("value")) == Some("ODBCSource")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers() {
        // §2.5, I01 / I02 in a French file.
        assert_eq!(number_text("1.5", true, ','), "1,5");
        assert_eq!(number_text("-3.0", true, ','), "-3,0");
        assert_eq!(number_text("-3", true, ','), "-3,0");
        assert_eq!(number_text("0.1", true, ','), "0,1");
        assert_eq!(number_text("123456789012.25", true, ','), "123456789012,25");
        assert_eq!(
            number_text("9007199254740993", false, ','),
            "9007199254740993"
        );
        assert_eq!(number_text("1.5", true, '.'), "1.5");
    }

    #[test]
    fn builder() {
        // I03.
        let mut q = add_column("", "clients", "nom");
        assert_eq!(q, "SELECT \"clients\".\"nom\"\nFROM \"clients\"");
        q = add_column(&q, "clients", "montant");
        q = add_column(&q, "commandes", "produit");
        assert_eq!(
            q,
            "SELECT \"clients\".\"nom\", \"clients\".\"montant\", \"commandes\".\"produit\"\nFROM \"clients\", \"commandes\""
        );
        // I04, §2.3's table.
        let c = |col: &str| column("clients", col);
        let v = |a: &str, b: &str| Operand::Values(a.into(), b.into());
        assert_eq!(
            condition(&c("montant"), Op::Between, &v("1", "5")),
            "\"clients\".\"montant\" BETWEEN 1 AND 5"
        );
        assert_eq!(
            condition(&c("nom"), Op::Contains, &v("ta", "")),
            "\"clients\".\"nom\" LIKE '%ta%'"
        );
        assert_eq!(
            condition(&c("nom"), Op::BeginsWith, &v("Al", "")),
            "\"clients\".\"nom\" LIKE 'Al%'"
        );
        assert_eq!(
            condition(&c("note"), Op::Empty, &v("", "")),
            "\"clients\".\"note\" IS NULL"
        );
        let other = Operand::Column(column("commandes", "cid"));
        assert_eq!(
            condition(&c("montant"), Op::Gt, &other),
            "\"clients\".\"montant\" > \"commandes\".\"cid\""
        );
        assert_eq!(
            condition(&c("nom"), Op::Eq, &v("Alpha", "")),
            "\"clients\".\"nom\" = 'Alpha'"
        );
        // I05, then a WHERE placed before it.
        let q = order_by(
            "SELECT \"clients\".\"nom\"\nFROM \"clients\"",
            &[c("montant")],
        );
        assert_eq!(
            q,
            "SELECT \"clients\".\"nom\"\nFROM \"clients\"\nORDER BY \"clients\".\"montant\""
        );
        let q = add_condition(&q, "A", "AND");
        let q = add_condition(&q, "B", "AND");
        assert_eq!(
            q,
            "SELECT \"clients\".\"nom\"\nFROM \"clients\"\nWHERE A\n   AND B\nORDER BY \"clients\".\"montant\""
        );
    }

    /// §2.6's clipboard XML, as observed.
    const STEP: &str = r#"<fmxmlsnippet type="FMObjectList"><Step enable="True" id="35" name="Importer enregistrements"><NoInteract state="True"/><DisableStepCollapsed state="False"/><Restore state="True"/><VerifySSLCertificates state="False"/><DataSourceType value="ODBCSource"/><Profile QueryType="Query" flags="1600" password="&quot;pX1&quot;" UserName="&quot;u1&quot;" dsn="BCTEST" FieldDelimiter="&#09;" IsPredefined="-1" FieldNameRow="0" DataType="ODBC"><Query>SELECT nom AS t FROM clients WHERE id &lt; 3</Query></Profile><ImportOptions CharacterSet="Windows" KeepOriginalData="False" PreserveContainer="False" MatchFieldNames="True" AutoEnter="True" SplitRepetitions="False" method="Add"/><Table id="1065089" name="fnd"/><TargetFields><Field FieldOptions="0" map="Import" id="6" name="t"/><Field FieldOptions="0" map="DoNotImport" id="7" name="n"/></TargetFields></Step></fmxmlsnippet>"#;

    #[test]
    fn step_xml() {
        let s = OdbcStep::from_xml(STEP).unwrap();
        assert!(s.no_interact && s.restore && !s.verify_ssl && s.match_names && s.auto_enter);
        assert_eq!(s.dsn, "BCTEST");
        assert_eq!(
            (s.user.as_str(), s.password.as_str()),
            ("\"u1\"", "\"pX1\"")
        );
        assert_eq!(unliteral(&s.user), "u1");
        assert_eq!(literal("pX1"), s.password);
        assert_eq!(s.query, "SELECT nom AS t FROM clients WHERE id < 3");
        assert_eq!((s.charset.as_str(), s.method.as_str()), ("Windows", "Add"));
        assert_eq!(s.table, (1065089, "fnd".into()));
        assert_eq!(s.targets.len(), 2);
        assert_eq!(s.targets[1].map, "DoNotImport");
        // Written back as FileMaker wrote it.
        let inner = STEP
            .trim_start_matches(r#"<fmxmlsnippet type="FMObjectList">"#)
            .trim_end_matches("</fmxmlsnippet>");
        assert_eq!(s.to_xml(), inner);
        // I07–I09: another query or DSN pasted back.
        let mut t = s.clone();
        t.query = "SELECT nope FROM clients".into();
        t.dsn = "NOPE".into();
        assert_eq!(OdbcStep::from_xml(&t.to_xml()), Some(t));
        // The step's line.
        assert_eq!(shown_query(&s.query), "SELECT nom AS t FROM clients WHER…");
        assert_eq!(shown_query("SELECT 1"), "SELECT 1");
        // Not an ODBC import.
        assert_eq!(
            OdbcStep::from_xml(&STEP.replace("ODBCSource", "File")),
            None
        );
    }

    #[test]
    fn literals() {
        assert_eq!(literal(r#"a"b\"#), r#""a\"b\\""#);
        assert_eq!(unliteral(&literal(r#"a"b\"#)), r#"a"b\"#);
        assert_eq!(unliteral("tester"), "tester");
        assert_eq!(unliteral("\""), "\"");
    }
}
