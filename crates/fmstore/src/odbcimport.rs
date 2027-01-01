//! IO-05 v1.2: Import Records from an ODBC data source, the parts that
//! need no driver.
//!
//! - [`DSN_ERROR`], [`QUERY_ERROR`]: the step's error codes (§2.6);
//! - [`number_text`]: a numeric column's value as field text (§2.5);
//! - the SQL query builder's text (§2.3): [`add_column`],
//!   [`condition`], [`add_condition`], [`order_by`];
//! - [`OdbcStep`]: the step's clipboard XML (§2.6), both ways;
//!   [`literal`] / [`unliteral`] for its credentials, kept as
//!   calculation text;
//! - v1.1–v1.2 (I10, I12–I14): the stored step. [`Profile`] is key `86`
//!   (`ODBC`, `0000`, the DSN, user name and password calculation texts,
//!   `06 40 00`, the query; texts XOR-5A after a length of one byte below
//!   128, else two bytes with the top bit set); [`OdbcStep::to_step`] /
//!   [`OdbcStep::of_step`] add the step record (source [`SOURCE`], flags
//!   [`FLAGS`]), parts `0001` / `0002` (the credentials compiled), key
//!   `84` (table, method, `06`, character set, the mapping bytes of
//!   [`MAP`]) and `F0` (each field's `FieldOptions`).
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
//! - key `86`: a text over 32 767 bytes is refused; read, the 3 bytes
//!   before the query are not checked, and a key that ends without a
//!   query has none (`None`);
//! - key `84`: after the character set, the field count as two bytes (as
//!   IO-04's `84`); the method `UpdateOnMatch` is `02` and `Update` `01`
//!   (IO-01 v1.2.1: *Mettre à jour* and *Remplacer*); the option byte is
//!   [`BY_NAME`] / [`AUTO_ENTER`] (`06` with both) and `08` for
//!   `AddRemainingRecords`, written only when on; a character-set byte
//!   other than those of [`CHARSETS`] reads as `Windows`;
//! - `87` is IO-01's import step's ([`crate::textio::import_records_step`]);
//!   *NoInteract* is [`crate::scripts::NO_DIALOG`] (cleared from
//!   [`FLAGS`] when off); `Restore` is the presence of key `84`;
//!   *VerifySSLCertificates* is not stored (read `False`);
//!   `SplitRepetitions`, `PreserveContainer` and `KeepOriginalData` are the
//!   option bits `01`, `10` and `20` of a file's import step.

use crate::scripts::{Calc, IMPORT_RECORDS, NO_DIALOG, Part, Step, length_prefixed};
use crate::tables::parse_id_value;
use crate::textio::{
    ADD_REMAINING, AUTO_ENTER, BY_NAME, Charset, Format, ImportOptions, import_records_step,
    xml_escape,
};
use crate::xmlimport::{Element, Node, parse};

/// Key `84` option bits (*Répartir les valeurs dans des enregistrements
/// distincts*, *Conserver les conteneurs*, *Conserver les données
/// d'origine*), beside [`AUTO_ENTER`], [`BY_NAME`] and [`ADD_REMAINING`].
pub const SPLIT: u8 = 0x01;
pub const KEEP_CONTAINERS: u8 = 0x10;
pub const KEEP_ORIGINAL: u8 = 0x20;

/// The step record's source (bytes 22–23) for ODBC (I12).
pub const SOURCE: u16 = 5;
/// The step record's flags (I12); [`NO_DIALOG`] is the `0080` bit.
pub const FLAGS: u16 = 0xC0A2;
/// `CharacterSet` values and their key-`84` bytes (I14; `UTF-16` is not
/// kept: written as `Windows`).
pub const CHARSETS: [(&str, u8); 5] = [
    ("Windows", 0),
    ("DOS", 1),
    ("Macintosh", 2),
    ("Unicode", 3),
    ("UTF-8", 5),
];
/// `map` values and their key-`84` bytes (I14).
pub const MAP: [(&str, u8); 3] = [("DoNotImport", 0), ("Import", 1), ("Match", 2)];

/// `method` values and their key-`84` bytes (IO-01 v1.2.1): *Ajouter*,
/// *Remplacer*, *Mettre à jour*. Any other value is *Ajouter*.
pub const METHODS: [(&str, u8); 3] = [("Add", 0), ("Update", 1), ("UpdateOnMatch", 2)];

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
    // (`nan` and `inf` are words, whatever Rust reads.)
    let digit = v.bytes().any(|b| b.is_ascii_digit());
    match v.trim().parse::<f64>() {
        Ok(_) if digit => v.trim().to_string(),
        _ => format!("'{}'", v.replace('\'', "''")),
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

/// The length (one byte below 128, else two with the top bit set: 130 =
/// `80 82`, I13) then the text XOR-5A; `None` over 32 767 bytes.
fn put_text(v: &mut Vec<u8>, s: &str) -> Option<()> {
    let t = crate::text::encode_text(s);
    match u16::try_from(t.len()).ok()? {
        n @ 0..=0x7F => v.extend(n.to_be_bytes().get(1)),
        n @ ..=0x7FFF => v.extend((n | 0x8000).to_be_bytes()),
        _ => return None,
    }
    v.extend(t);
    Some(())
}

fn take_text(r: &mut &[u8]) -> Option<String> {
    let (&a, mut rest) = r.split_first()?;
    let mut n = usize::from(a);
    if a & 0x80 != 0 {
        let (&b, more) = rest.split_first()?;
        n = usize::from(a & 0x7F) << 8 | usize::from(b);
        rest = more;
    }
    let (t, rest) = rest.split_at_checked(n)?;
    *r = rest;
    crate::text::decode_text(t).ok()
}

/// The bytes between the password and the query (I13).
const BEFORE_QUERY: [u8; 3] = [0x06, 0x40, 0x00];

impl Profile {
    /// Reads key `86`; `None` when it is not an `ODBC` source.
    pub fn read(k86: &[u8]) -> Option<Self> {
        let mut r = k86.strip_prefix(b"ODBC")?.get(2..)?;
        let dsn = take_text(&mut r)?;
        let user = take_text(&mut r)?;
        let password = take_text(&mut r)?;
        let query = r.get(BEFORE_QUERY.len()..).and_then(|mut q| {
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
        v.extend(BEFORE_QUERY);
        put_text(&mut v, self.query.as_deref().unwrap_or_default())?;
        Some(v)
    }
}

/// Key `84` (I14): the occurrence, method, option bits, character set,
/// and (field, mapping byte) in order.
pub(crate) type Options84 = (u32, u8, u8, u8, Vec<(u32, u8)>);

pub(crate) fn take_id(r: &mut &[u8]) -> Option<u32> {
    let (&n, _) = r.split_first()?;
    let (v, rest) = r.split_at_checked(usize::from(n) + 1)?;
    *r = rest;
    parse_id_value(v.get(1..)?)
}

pub(crate) fn read_84(mut r: &[u8]) -> Option<Options84> {
    let occurrence = take_id(&mut r)?;
    let (h, rest) = r.split_at_checked(5)?;
    r = rest;
    let mut map = vec![];
    for _ in 0..u16::from_be_bytes([h[3], h[4]]) {
        let f = take_id(&mut r)?;
        let (&m, rest) = r.split_first()?;
        r = rest;
        map.push((f, m));
    }
    Some((occurrence, h[0], h[1], h[2], map))
}

pub(crate) fn write_84(o: &Options84) -> Option<Vec<u8>> {
    let mut v = length_prefixed(o.0)?;
    v.extend([o.1, o.2, o.3]);
    v.extend(u16::try_from(o.4.len()).ok()?.to_be_bytes());
    for &(f, m) in &o.4 {
        v.extend(length_prefixed(f)?);
        v.push(m);
    }
    Some(v)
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
    pub add_remaining: bool,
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
            "<ImportOptions CharacterSet=\"{}\" KeepOriginalData=\"{}\" PreserveContainer=\"{}\" MatchFieldNames=\"{}\" AutoEnter=\"{}\" SplitRepetitions=\"{}\"{} method=\"{}\"/>",
            e(&self.charset),
            tf(self.keep_original),
            tf(self.preserve_container),
            tf(self.match_names),
            tf(self.auto_enter),
            tf(self.split_repetitions),
            if self.add_remaining {
                " AddRemainingRecords=\"True\""
            } else {
                ""
            },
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
            add_remaining: ob("AddRemainingRecords"),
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

    /// The step as stored (I10, I12–I14), as a step set up in the
    /// dialogs: `occurrence` is the `<Table>` in this file, `field` a
    /// target's field id there (`None`: left out), `user` / `password` the
    /// credentials compiled (parts `0001` / `0002`). `None` when a text or
    /// an id does not fit.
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
        // IO-01's skeleton for `F0` and `87`; `84` is written below.
        let o = ImportOptions {
            format: Format::Tab,
            charset: Charset::Windows,
            occurrence,
            method: crate::textio::Method::Add,
            options: 0,
            mapping: vec![],
            auto_enter,
            source: None,
            xlsx: None,
            xml_file: None,
        };
        let mut s = import_records_step(vec![], &o)?;
        s.enabled = self.enabled;
        s.param = SOURCE;
        s.flags = FLAGS & if self.no_interact { !0 } else { !NO_DIALOG };
        s.raw.insert(0x86, self.profile().bytes()?);
        let byte = |table: &[(&str, u8)], v: &str| table.iter().find(|e| e.0 == v).map(|e| e.1);
        let k84 = (
            occurrence,
            byte(&METHODS, &self.method).unwrap_or(0),
            if self.match_names { BY_NAME } else { 0 }
                | if self.add_remaining { ADD_REMAINING } else { 0 }
                | if self.auto_enter { AUTO_ENTER } else { 0 }
                | if self.split_repetitions { SPLIT } else { 0 }
                | if self.preserve_container {
                    KEEP_CONTAINERS
                } else {
                    0
                }
                | if self.keep_original { KEEP_ORIGINAL } else { 0 },
            byte(&CHARSETS, &self.charset).unwrap_or(0),
            targets
                .iter()
                .map(|(f, t)| (*f, byte(&MAP, &t.map).unwrap_or(0)))
                .collect(),
        );
        s.raw.insert(0x84, write_84(&k84)?);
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
        let o = s.raw.get(&0x84).and_then(|k| read_84(k));
        // `F0`: `00`, a count, then (field, option byte).
        let mut f0 = vec![];
        if let Some(mut r) = s.raw.get(&0xF0).and_then(|k| k.get(3..)) {
            while let Some(f) = take_id(&mut r) {
                let Some((&b, rest)) = r.split_first() else {
                    break;
                };
                r = rest;
                f0.push((f, u32::from(b)));
            }
        }
        let name = |table: &[(&'static str, u8)], b: u8, or: &'static str| {
            table.iter().find(|e| e.1 == b).map_or(or, |e| e.0)
        };
        let bits = o.as_ref().map_or(0, |o| o.2);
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
            charset: name(&CHARSETS, o.as_ref().map_or(0, |o| o.3), "Windows").into(),
            method: name(&METHODS, o.as_ref().map_or(0, |o| o.1), "Add").into(),
            keep_original: bits & KEEP_ORIGINAL != 0,
            preserve_container: bits & KEEP_CONTAINERS != 0,
            match_names: bits & BY_NAME != 0,
            auto_enter: bits & AUTO_ENTER != 0,
            split_repetitions: bits & SPLIT != 0,
            add_remaining: bits & ADD_REMAINING != 0,
            table: o.as_ref().map_or((0, String::new()), |o| (o.0, table(o.0))),
            targets: o.as_ref().map_or(Vec::new(), |o| {
                o.4.iter()
                    .map(|&(f, m)| Target {
                        options: f0.iter().find(|e| e.0 == f).map_or(0, |e| e.1),
                        map: name(&MAP, m, "DoNotImport").into(),
                        id: f,
                        name: field(o.0, f),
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
        // Words, whatever Rust reads as a number.
        for w in ["nan", "inf", "Infinity"] {
            let want = format!("\"clients\".\"nom\" = '{w}'");
            assert_eq!(condition(&c("nom"), Op::Eq, &v(w, "")), want);
        }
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
        // The three options are kept in the step's bytes.
        for on in [false, true] {
            let mut s = s.clone();
            (s.split_repetitions, s.preserve_container, s.keep_original) = (on, on, on);
            let step = s.to_step(129, |_| Some(1), None, None).unwrap();
            let back = OdbcStep::of_step(&step, |_| String::new(), |_, _| String::new()).unwrap();
            assert_eq!(
                (
                    back.split_repetitions,
                    back.preserve_container,
                    back.keep_original
                ),
                (on, on, on)
            );
        }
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
        // I13: `06 40 00` before the query.
        let mut k = k86.clone();
        k.extend([0x06, 0x40, 0x00, q.len() as u8]);
        k.extend(x(q));
        assert_eq!(p.bytes().unwrap(), k);
        assert_eq!(Profile::read(&k), Some(p.clone()));
        // No query after it: not a text query.
        let mut k = k86.clone();
        k.extend([0, 0, 1]);
        assert_eq!(Profile::read(&k).unwrap().query, None);
        assert_eq!(Profile::read(b"TABS\x00\x01"), None);
        // I13: 130-character DSN and user/password texts of 132, a query of
        // 214: two-byte lengths with the top bit set.
        let long = Profile {
            dsn: "d".repeat(130),
            user: format!("\"{}\"", "u".repeat(130)),
            password: format!("\"{}\"", "p".repeat(130)),
            query: Some(format!("SELECT {}", "a".repeat(207))),
        };
        let b = long.bytes().unwrap();
        assert_eq!(&b[6..8], [0x80, 0x82]);
        assert_eq!(&b[8 + 130..10 + 130], [0x80, 0x84]);
        let at = 6 + 132 + 134 * 2;
        assert_eq!(&b[at..at + 5], [0x06, 0x40, 0x00, 0x80, 0xD6]);
        assert_eq!(Profile::read(&b), Some(long));
        assert_eq!(
            Profile {
                query: Some("x".repeat(0x8000)),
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
        // I12: source 0005, flags C0A2.
        assert_eq!((st.param, st.param2, st.flags), (5, 0x0200, 0xC0A2));
        assert_eq!(Profile::read(&st.raw[&0x86]), Some(p));
        // I14: `84` = the table, method 00, 06, Windows 00, then the
        // fields with their mapping bytes (Import 01, DoNotImport 00).
        let k84 = &st.raw[&0x84];
        assert_eq!(k84[5..8], [0x00, 0x06, 0x00]);
        assert_eq!(k84[10..], [2, 1, 6, 1, 2, 1, 7, 0]);
        for (xml, cs, m) in [
            ("Unicode", 3, "Update"),
            ("UTF-8", 5, "Add"),
            ("Macintosh", 2, "Add"),
            ("DOS", 1, "UpdateOnMatch"),
        ] {
            let mut v = s.clone();
            v.charset = xml.into();
            v.method = m.into();
            let k = &v.to_step(1065089, id, None, None).unwrap().raw[&0x84];
            let method = ["Add", "Update", "UpdateOnMatch"]
                .iter()
                .position(|x| *x == m);
            assert_eq!((usize::from(k[5]), k[7]), (method.unwrap(), cs));
        }
        // Copied back as it was pasted, never as *Remplacer* (`Update`).
        for (m, rest) in [("Update", false), ("UpdateOnMatch", true)] {
            let mut v = s.clone();
            (v.method, v.add_remaining) = (m.into(), rest);
            v = OdbcStep::from_xml(&v.to_xml()).unwrap();
            let st = v.to_step(1065089, id, None, None).unwrap();
            let names = |_, f: u32| ["t", "n"][f as usize - 6].into();
            let back = OdbcStep::of_step(&st, |_| "fnd".into(), names).unwrap();
            assert_eq!((&*back.method, back.add_remaining), (m, rest));
            assert_eq!(back, v);
        }
        let mut v = s.clone();
        (v.charset, v.method) = ("UTF-16".into(), "Replace".into());
        let k = &v.to_step(1065089, id, None, None).unwrap().raw[&0x84];
        assert_eq!((k[5], k[7]), (0, 0));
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
