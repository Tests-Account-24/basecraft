//! IO-05 v1.1: Import Records from an ODBC data source, the parts that
//! need no driver.
//!
//! - [`DSN_ERROR`], [`QUERY_ERROR`]: the step's error codes (§2.6);
//! - [`number_text`]: a numeric column's value as field text (§2.5);
//! - the SQL query builder's text (§2.3): [`add_column`],
//!   [`condition`], [`add_condition`], [`order_by`];
//! - [`OdbcStep`]: the step's clipboard XML (§2.6), both ways;
//!   [`literal`] / [`unliteral`] for its credentials, kept as
//!   calculation text;
//! - v1.1 (I10): the stored step. [`Profile`] is key `86` (`ODBC`,
//!   `0000`, the DSN, user name and password calculation texts, 2–3
//!   bytes, the query, texts XOR-5A); [`OdbcStep::to_step`] /
//!   [`OdbcStep::of_step`] add parts `0001` / `0002` (the credentials
//!   compiled) and keys `84` / `F0` (IO-04's mapping and field options).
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
//! - key `86`: texts have a one-byte length below `80` (the spec gives
//!   no longer form: a longer text is refused when written); the 2–3 bytes before the query are
//!   written `00 00 00`; read, the query is the text that ends the key
//!   after 2, else 3 bytes, else `None` (not a text query);
//! - the step's other keys are those of IO-01's import step
//!   ([`crate::textio::import_records_step`]: record bytes, flags, `87`);
//!   *NoInteract* is [`crate::scripts::NO_DIALOG`]; `Restore` is the
//!   presence of key `84`; *VerifySSLCertificates* is not stored (read
//!   `False`); `FieldOptions` is the field's `F0` byte; `map` `Match`,
//!   `method` `Replace` / `Update` and `CharacterSet` other than
//!   `Windows` (written `Unicode`, read as UTF-8) were not observed;
//!   `KeepOriginalData`, `PreserveContainer` and `SplitRepetitions` are
//!   not stored (read `False`).

use crate::scripts::{Calc, IMPORT_RECORDS, NO_DIALOG, Part, Step};
use crate::textio::{
    AUTO_ENTER, BY_NAME, Charset, Format, ImportOptions, Map, Method, import_options_of,
    import_records_step, xml_escape,
};
use crate::xmlimport::{Element, Node, parse};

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

/// Key `86` of the step (I10).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Profile {
    pub dsn: String,
    /// Calculation text ([`literal`]).
    pub user: String,
    /// Calculation text, in clear.
    pub password: String,
    /// The SQL text; `None`: the key ends without one.
    pub query: Option<String>,
}

/// A length byte then the text XOR-5A; `None` from `80` bytes.
fn put_text(v: &mut Vec<u8>, s: &str) -> Option<()> {
    let t = crate::text::encode_text(s);
    v.push(u8::try_from(t.len()).ok().filter(|n| *n < 0x80)?);
    v.extend(t);
    Some(())
}

fn take_text(r: &mut &[u8]) -> Option<String> {
    let (&n, rest) = r.split_first()?;
    let (t, rest) = rest.split_at_checked(usize::from(n))?;
    *r = rest;
    crate::text::decode_text(t).ok()
}

impl Profile {
    /// Reads key `86`; `None` when it is not an `ODBC` source.
    pub fn read(k86: &[u8]) -> Option<Self> {
        let mut r = k86.strip_prefix(b"ODBC")?.get(2..)?;
        let dsn = take_text(&mut r)?;
        let user = take_text(&mut r)?;
        let password = take_text(&mut r)?;
        let query = [2, 3].into_iter().find_map(|skip| {
            let mut q = r.get(skip..)?;
            let t = take_text(&mut q)?;
            q.is_empty().then_some(t)
        });
        Some(Self {
            dsn,
            user,
            password,
            query,
        })
    }

    /// Key `86`; `None` when a text is too long.
    pub fn bytes(&self) -> Option<Vec<u8>> {
        let mut v = b"ODBC\x00\x00".to_vec();
        for t in [&self.dsn, &self.user, &self.password] {
            put_text(&mut v, t)?;
        }
        v.extend([0, 0, 0]);
        put_text(&mut v, self.query.as_deref().unwrap_or_default())?;
        Some(v)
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
        Self::from_element(find_step(&parse(xml).ok()?)?)
    }

    /// `st`, a `<Step>` element, when it is step 35 with an ODBC source.
    pub fn from_element(st: &Element) -> Option<Self> {
        if !is_odbc_step(st) {
            return None;
        }
        let on = |n: &Element, k: &str| n.attr(k) == Some("True");
        let state = |k: &str| kid(st, k).is_some_and(|n| on(n, "state"));
        let p = kid(st, "Profile")?;
        let a = |n: &Element, k: &str| n.attr(k).unwrap_or("").to_string();
        let o = kid(st, "ImportOptions");
        let ob = |k: &str| o.is_some_and(|o| on(o, k));
        let table = kid(st, "Table");
        Some(Self {
            enabled: st.attr("enable") != Some("False"),
            no_interact: state("NoInteract"),
            collapsed: state("DisableStepCollapsed"),
            restore: state("Restore"),
            verify_ssl: state("VerifySSLCertificates"),
            dsn: a(p, "dsn"),
            user: a(p, "UserName"),
            password: a(p, "password"),
            query: kid(p, "Query").map_or(String::new(), Element::text),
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
            targets: kid(st, "TargetFields").map_or(Vec::new(), |t| {
                t.all("Field")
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

    /// Key `86` of the step.
    pub fn profile(&self) -> Profile {
        Profile {
            dsn: self.dsn.clone(),
            user: self.user.clone(),
            password: self.password.clone(),
            query: Some(self.query.clone()),
        }
    }

    /// The step as stored (I10), as a step set up in the dialogs:
    /// `occurrence` is the `<Table>` in this file, `field` a target's
    /// field id there (`None`: left out), `user` / `password` the
    /// credentials compiled (parts `0001` / `0002`). `None` when a text
    /// or an id does not fit.
    pub fn to_step(
        &self,
        occurrence: u32,
        field: impl Fn(&Target) -> Option<u32>,
        user: Option<Calc>,
        password: Option<Calc>,
    ) -> Option<Step> {
        let targets: Vec<(u32, &Target)> = self
            .targets
            .iter()
            .filter_map(|t| Some((field(t)?, t)))
            .collect();
        let mut auto_enter: Vec<(u32, u8)> = targets
            .iter()
            .map(|(f, t)| (*f, u8::try_from(t.options).unwrap_or(0)))
            .collect();
        auto_enter.sort_unstable();
        let o = ImportOptions {
            format: Format::Tab,
            charset: match self.charset.as_str() {
                "Windows" => Charset::Windows,
                _ => Charset::Utf8,
            },
            occurrence,
            method: match self.method.as_str() {
                "Replace" => Method::Replace,
                "Update" => Method::Update,
                _ => Method::Add,
            },
            options: if self.match_names { BY_NAME } else { 0 }
                | if self.auto_enter { AUTO_ENTER } else { 0 },
            mapping: targets
                .iter()
                .map(|(f, t)| {
                    let m = match t.map.as_str() {
                        "Import" => Map::Import,
                        "Match" => Map::Match,
                        _ => Map::Skip,
                    };
                    (*f, m)
                })
                .collect(),
            auto_enter,
            source: None,
            xlsx: None,
            xml_file: None,
        };
        let mut s = import_records_step(vec![], &o)?;
        s.enabled = self.enabled;
        if !self.no_interact {
            s.flags &= !NO_DIALOG;
        }
        s.raw.insert(0x86, self.profile().bytes()?);
        if !self.restore {
            s.raw.remove(&0x84);
            s.raw.remove(&0xF0);
        }
        for (n, calc) in [(1, user), (2, password)] {
            if calc.is_some() {
                let part = Part {
                    calc,
                    ..Part::default()
                };
                s.parts.insert(n, part);
            }
        }
        Some(s)
    }

    /// A stored step with an ODBC source (key `86` `ODBC`), as copied;
    /// `table` names an occurrence, `field` a field of an occurrence.
    pub fn of_step(
        s: &Step,
        table: impl Fn(u32) -> String,
        field: impl Fn(u32, u32) -> String,
    ) -> Option<Self> {
        if s.code != IMPORT_RECORDS {
            return None;
        }
        let p = Profile::read(s.raw.get(&0x86)?)?;
        let o = import_options_of(s, Format::Tab, &[]);
        let bits = o.as_ref().map_or(0, |o| o.options);
        let options = |f: u32| {
            o.as_ref()
                .and_then(|o| o.auto_enter.iter().find(|e| e.0 == f))
                .map_or(0, |e| u32::from(e.1))
        };
        Some(Self {
            enabled: s.enabled,
            no_interact: s.flags & NO_DIALOG != 0,
            collapsed: false,
            restore: o.is_some(),
            verify_ssl: false,
            dsn: p.dsn,
            user: p.user,
            password: p.password,
            query: p.query.unwrap_or_default(),
            charset: match o.as_ref().map(|o| o.charset) {
                Some(Charset::Utf8) => "Unicode",
                _ => "Windows",
            }
            .into(),
            method: match o.as_ref().map(|o| o.method) {
                Some(Method::Replace) => "Replace",
                Some(Method::Update) => "Update",
                _ => "Add",
            }
            .into(),
            keep_original: false,
            preserve_container: false,
            match_names: bits & BY_NAME != 0,
            auto_enter: bits & AUTO_ENTER != 0,
            split_repetitions: false,
            table: o
                .as_ref()
                .map_or((0, String::new()), |o| (o.occurrence, table(o.occurrence))),
            targets: o.as_ref().map_or(Vec::new(), |o| {
                o.mapping
                    .iter()
                    .map(|&(f, m)| Target {
                        options: options(f),
                        map: match m {
                            Map::Import => "Import",
                            Map::Skip => "DoNotImport",
                            Map::Match => "Match",
                        }
                        .into(),
                        id: f,
                        name: field(o.occurrence, f),
                    })
                    .collect()
            }),
        })
    }
}

fn kid<'a>(e: &'a Element, name: &'a str) -> Option<&'a Element> {
    e.all(name).next()
}

/// Step 35 with `<DataSourceType value="ODBCSource"/>`.
fn is_odbc_step(st: &Element) -> bool {
    st.name == "Step"
        && st.attr("id") == Some("35")
        && kid(st, "DataSourceType").and_then(|d| d.attr("value")) == Some("ODBCSource")
}

fn find_step(e: &Element) -> Option<&Element> {
    if is_odbc_step(e) {
        return Some(e);
    }
    e.children.iter().find_map(|c| match c {
        Node::El(c) => find_step(c),
        Node::Text(_) => None,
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
        // Not an ODBC import.
        assert_eq!(
            OdbcStep::from_xml(&STEP.replace("ODBCSource", "File")),
            None
        );
    }

    /// I10: the stored step of `IEMP` (pasted XML).
    #[test]
    fn stored_step() {
        let q = "SELECT nom AS t FROM clients WHERE 1=0";
        let x = |s: &str| -> Vec<u8> { s.bytes().map(|c| c ^ 0x5A).collect() };
        let mut k86 = b"ODBC\x00\x00".to_vec();
        for t in ["BCTEST", "\"u1\"", "\"pX1\""] {
            k86.push(t.len() as u8);
            k86.extend(x(t));
        }
        let p = Profile {
            dsn: "BCTEST".into(),
            user: "\"u1\"".into(),
            password: "\"pX1\"".into(),
            query: Some(q.into()),
        };
        // 2 or 3 bytes before the query (🔸).
        for gap in [&[0u8, 0][..], &[0, 0, 0]] {
            let mut k = k86.clone();
            k.extend(gap);
            k.push(q.len() as u8);
            k.extend(x(q));
            assert_eq!(Profile::read(&k), Some(p.clone()));
        }
        let b = p.bytes().unwrap();
        assert!(b.starts_with(&k86));
        assert_eq!(Profile::read(&b), Some(p.clone()));
        // No text after the gap: not a text query.
        let mut k = k86.clone();
        k.extend([0, 0, 1]);
        assert_eq!(Profile::read(&k).unwrap().query, None);
        assert_eq!(Profile::read(b"TABS\x00\x01"), None);
        assert_eq!(
            Profile {
                query: Some("x".repeat(128)),
                ..p.clone()
            }
            .bytes(),
            None
        );

        // The pasted step: parts 0001 / 0002 hold the credentials compiled
        // (`05` = 13022F6B00, 13032A026B00).
        let mut s = OdbcStep::from_xml(STEP).unwrap();
        s.query = q.into();
        let c = |t: &str| crate::layouts::text_calc(&unliteral(t)).unwrap();
        assert_eq!(c(&s.user).source, [0x13, 0x02, 0x2F, 0x6B, 0x00]);
        assert_eq!(c(&s.password).source, [0x13, 0x03, 0x2A, 0x02, 0x6B, 0x00]);
        let id = |t: &Target| Some(t.id);
        let st = s
            .to_step(1065089, id, Some(c(&s.user)), Some(c(&s.password)))
            .unwrap();
        assert_eq!(st.code, IMPORT_RECORDS);
        assert_eq!(Profile::read(&st.raw[&0x86]), Some(p));
        assert_eq!(st.parts[&1].calc, Some(c(&s.user)));
        assert_eq!(st.parts[&2].calc, Some(c(&s.password)));
        assert!(st.raw.contains_key(&0x84) && st.raw.contains_key(&0xF0));
        // And copied back.
        let back = OdbcStep::of_step(
            &st,
            |_| "fnd".into(),
            |_, f| ["t", "n"][f as usize - 6].into(),
        );
        assert_eq!(back, Some(s.clone()));
        // No import order: no `84` / `F0`, `Restore` off.
        let mut s2 = s.clone();
        s2.restore = false;
        s2.no_interact = false;
        let st2 = s2.to_step(1, id, None, None).unwrap();
        assert!(!st2.raw.contains_key(&0x84) && st2.parts.is_empty());
        assert_eq!(st2.flags & NO_DIALOG, 0);
        let b2 = OdbcStep::of_step(&st2, |_| String::new(), |_, _| String::new()).unwrap();
        assert!(!b2.restore && !b2.no_interact && b2.targets.is_empty());
    }

    #[test]
    fn literals() {
        assert_eq!(literal(r#"a"b\"#), r#""a\"b\\""#);
        assert_eq!(unliteral(&literal(r#"a"b\"#)), r#"a"b\"#);
        assert_eq!(unliteral("tester"), "tester");
        assert_eq!(unliteral("\""), "\"");
    }
}
