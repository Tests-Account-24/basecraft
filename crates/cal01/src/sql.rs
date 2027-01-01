//! CAL-41a v1.1 and CAL-41b v1.2: `ExecuteSQL` / `ExecuteSQLe`, a small
//! SQL engine over [`crate::Context::sql_table`] and, for the system
//! tables, [`crate::Design`].
//!
//! Supported: `SELECT [DISTINCT|ALL] items FROM sources [WHERE c]
//! [GROUP BY e, …] [HAVING c]`, joined by `UNION [ALL]`, then
//! `[ORDER BY e|n [ASC|DESC], …] [OFFSET n ROW[S]] [FETCH FIRST|NEXT n
//! ROW[S] ONLY]`. Sources: occurrences with aliases, `[INNER] JOIN … ON`,
//! `LEFT [OUTER] JOIN … ON`, `CROSS JOIN` and the comma join; each
//! occurrence is a table. `*` and `alias.*`; `+` / `-` between texts
//! (§2.7); a column next to an aggregate without `GROUP BY` is refused
//! (8309, FQL0025 at the first item). `FileMaker_ValueLists` from [`Design::value_lists`]. Scalar, `IN` and `EXISTS` subqueries (correlated
//! too). `IN`, `BETWEEN`, `LIKE`, `IS [NOT] NULL`, `AND` / `OR` / `NOT`,
//! `+ - * / ||`, aggregates, the CAL-41b §2.2 functions, `CAST`, `CASE`,
//! `?` arguments, `DATE` / `TIME` / `TIMESTAMP '…'` literals,
//! `CURRENT_DATE` / `CURRENT_TIME` / `CURRENT_TIMESTAMP`. Names ignore
//! case, double quotes allowed.
//!
//! Errors (CAL-41a §2.7 v1.1): the line is always 1. An unknown name
//! (FQL0002, 0007, 0009, 0030) is at the number of characters before it
//! (a qualified column at its qualifier); a syntax error (FQL0001) at the
//! 1-based position of the clause word holding it (`SELECT`, `FROM`, `JOIN`,
//! `WHERE`, `ON`, `GROUP`, `HAVING`, `ORDER`, `OFFSET`, `FETCH`; an unclosed
//! quote or an unknown character too), or of the word itself when it stands
//! between clauses (`SELEC`, `ESCAPE`) or is `POSITION` / `CHAR_LENGTH`.
//! INSERT, UPDATE and DELETE: `? ERROR:  (3): Unavailable command`.
//!
//! Choices (🔸 or silent in the specs):
//! - `ESCAPE` is a syntax error; `_` in `LIKE` is one character.
//! - Text in a number field (CAL-41a §2.3 v1.1) is a value of its own: it
//!   reads empty, is not NULL, `CAST … AS VARCHAR` gives the text. Against
//!   a number it is greater than every number except 0, which it equals:
//!   the one rule that gives both `abc > 50` (CAL-41b §2.1 `IN`) and the
//!   `EXISTS` count 8 (record 33 pairs with record 7, `n` = 0). Ponytail:
//!   a guess fitted to two observations, revisit when FileMaker's rule is
//!   known. Aggregates other than COUNT skip it.
//! - Sorting: NULL < numbers < dates / timestamps < times < text; text by
//!   code point, leading spaces ignored, trailing ones kept.
//! - Times read `HH:MM:SS`; a container is its text. A missing `?`
//!   argument is NULL.
//! - Functions and division round to 16 decimals (`1/3`, `SQRT(2)`); an
//!   argument NULL gives NULL (`COALESCE` / `NULLIF` aside); `DAYNAME` and
//!   `MONTHNAME` are in the application's language, French or English.
//! - An unknown qualifier is FQL0009 too; a column name found in several
//!   sources is the first one's; `UNION` without `ALL` removes duplicate
//!   rows of the whole result; `ORDER BY` after a `UNION` takes positions
//!   or the first `SELECT`'s item names.
//! - System tables (CAL-41b §2.5) list local occurrences by name without
//!   case, fields by id; `FileMaker_BaseTableFields`' columns are named
//!   `BaseTableName`, `FieldName`, … as `FileMaker_Fields`; a container
//!   is `binary`, a summary field `Summary`.
//! - A write statement is EvaluationError 3.

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

use cal02::{Decimal, Number};

use crate::design::{Design, Field};
use crate::{Context, LocaleElements, Value};

/// The type of a number calculation's column: its `?` reads empty (CAL-17
/// v1.4 LK14), a number field's does not.
pub const NUMBER_RESULT: &str = "NumberResult";

/// What `ExecuteSQL` reads of a table occurrence: every record of its
/// table (not the found set), in creation order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SqlTable {
    /// (field name, data type: `Text`, `Number`, `Date`, `Time`,
    /// `Timestamp`, `Container` or [`NUMBER_RESULT`]), in creation order.
    pub columns: Vec<(String, String)>,
    /// One value per column for each record; empty text is NULL.
    pub rows: Vec<Vec<Value>>,
    /// Each record's `ROWID` and `ROWMODID` (CAL-D7 R20), when it has them.
    pub ids: Option<Vec<[u64; 2]>>,
}

/// A refused query (CAL-41a §2.7, CAL-41b §2.6).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SqlError {
    /// `FQL0001`, …; empty for a write statement.
    pub fql: &'static str,
    /// What `EvaluationError` gives: 8310 syntax, 8309 other, 3 write.
    pub code: u32,
    pub line: usize,
    pub column: usize,
    pub message: String,
}

impl SqlError {
    /// `ExecuteSQLe`'s result.
    pub fn text(&self) -> String {
        if self.fql.is_empty() {
            return format!("? ERROR:  ({}): {}", self.code, self.message);
        }
        format!(
            "? ERROR: {}/({}:{}): {}",
            self.fql, self.line, self.column, self.message
        )
    }
}

const DAY_MICROS: i128 = 86_400_000_000;

#[derive(Clone, Debug, PartialEq)]
enum V {
    Null,
    Num(Decimal),
    /// A number field's number and its text, which only `CAST ( … AS
    /// VARCHAR )` reads (REC-06 V15, V17): elsewhere [`V::plain`].
    Typed(Decimal, String),
    Text(String),
    /// Text in a number field (module notes).
    NumText(String),
    /// The `?` a number field holds after an error (SCR-13 v1.5): reads
    /// `?`, as do its sum and (🔸) average; else [`V::NumText`].
    NumError,
    /// Day serial (cal15).
    Date(i64),
    Time(i128),
    /// Microseconds since 0001-01-01 (cal15).
    Ts(i128),
    Bool(bool),
}

fn hms(us: i128) -> String {
    let s = us.div_euclid(1_000_000);
    format!("{:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
}

fn ymd(serial: i64) -> String {
    let (y, m, d) = cal15::cal::ymd(serial);
    format!("{y:04}-{m:02}-{d:02}")
}

fn ts_date(us: i128) -> i64 {
    (us.div_euclid(DAY_MICROS) + 1) as i64
}

impl V {
    fn from_value(v: &Value, ty: &str, loc: &'static LocaleElements) -> V {
        match v {
            Value::Number(None) => V::Null,
            Value::Number(Some(n)) => V::Num(n.visible()),
            // The decimal comma as a point (V17).
            Value::Typed { number, text } => {
                let text = text.replace(loc.decimal_sep, ".");
                V::Typed(number.visible(), text)
            }
            Value::Temporal(cal15::Value::Date { serial, .. }) => V::Date(*serial),
            Value::Temporal(cal15::Value::Time { micros, .. }) => V::Time(*micros),
            Value::Temporal(cal15::Value::Timestamp(us, _)) => V::Ts(*us),
            v => match v.to_text(loc) {
                t if t.is_empty() => V::Null,
                t if ty == "Number" && t == "?" => V::NumError,
                t if ty == "Number" || ty == NUMBER_RESULT => {
                    parse_num(t.trim()).map_or(V::NumText(t), V::Num)
                }
                t => V::Text(t),
            },
        }
    }

    /// The output form (CAL-41a §2.3), locale-free.
    fn out(&self) -> String {
        match self {
            V::Null | V::NumText(_) => String::new(),
            V::NumError => "?".into(),
            V::Num(x) | V::Typed(x, _) => cal02::decimal_to_text(x, '.'),
            V::Text(t) => t.clone(),
            V::Date(s) => ymd(*s),
            V::Time(us) => hms(*us),
            V::Ts(us) => format!("{} {}", ymd(ts_date(*us)), hms(us.rem_euclid(DAY_MICROS))),
            V::Bool(b) => u8::from(*b).to_string(),
        }
    }

    /// The text of a value, a number field's text included.
    fn text(&self) -> String {
        match self {
            V::NumText(t) | V::Typed(_, t) => t.clone(),
            v => v.out(),
        }
    }

    fn plain(self) -> V {
        match self {
            V::Typed(x, _) => V::Num(x),
            v => v,
        }
    }

    fn num(&self) -> Option<Decimal> {
        match self {
            V::Num(x) | V::Typed(x, _) => Some(x.clone()),
            V::Text(t) => parse_num(t.trim()),
            _ => None,
        }
    }

    /// Microseconds of a date or timestamp.
    fn instant(&self) -> Option<i128> {
        match self {
            V::Date(s) => Some((i128::from(*s) - 1) * DAY_MICROS),
            V::Ts(us) => Some(*us),
            _ => None,
        }
    }

    fn is_null(&self) -> bool {
        matches!(self, V::Null)
    }

    /// What `DISTINCT` and `UNION` compare.
    fn key(&self) -> (u8, String) {
        match self {
            V::Null => (0, String::new()),
            V::NumText(t) => (1, t.clone()),
            v => (2, v.out()),
        }
    }
}

/// `[+-]digits[.digits][e[+-]digits]` (or `.digits`), nothing else.
fn parse_num(s: &str) -> Option<Decimal> {
    let (neg, s) = match s.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, s.strip_prefix('+').unwrap_or(s)),
    };
    let (mant, exp) = match s.find(['e', 'E']) {
        Some(i) => (&s[..i], s[i + 1..].parse::<i16>().ok()?.into()),
        None => (s, 0),
    };
    let (int, frac) = mant.split_once('.').unwrap_or((mant, ""));
    let digits = format!("{int}{frac}");
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some(Decimal::from_digits(neg, &digits, exp - frac.len() as i64))
}

/// The whole part of a number.
fn int_of(d: &Decimal) -> Option<i64> {
    Number::exact(d.clone()).ok()?.to_i64()
}

/// Equality and comparison: case-sensitive text, a text argument converted
/// for a number, a text never equal to a date, a number field's text as in
/// the module notes.
fn compare(a: &V, b: &V) -> Option<Ordering> {
    match (a, b) {
        (V::NumError, b) => compare(&V::NumText("?".into()), b),
        (a, V::NumError) => compare(a, &V::NumText("?".into())),
        (V::Num(x), V::Num(y)) => Some(x.cmp(y)),
        (V::NumText(_), V::Num(y)) => Some(if y.is_zero() {
            Ordering::Equal
        } else {
            Ordering::Greater
        }),
        (V::Num(_), V::NumText(_)) => compare(b, a).map(Ordering::reverse),
        (V::Num(x), V::Text(_)) => Some(x.cmp(&b.num()?)),
        (V::Text(_), V::Num(y)) => Some(a.num()?.cmp(y)),
        (V::Text(x) | V::NumText(x), V::Text(y) | V::NumText(y)) => Some(x.cmp(y)),
        (V::Time(x), V::Time(y)) => Some(x.cmp(y)),
        (V::Bool(x), V::Bool(y)) => Some(x.cmp(y)),
        _ => Some(a.instant()?.cmp(&b.instant()?)),
    }
}

/// `ORDER BY` order (CAL-41a §2.5): NULL and empty first, text by code
/// point without its leading spaces.
fn sort_cmp(a: &V, b: &V) -> Ordering {
    let rank = |v: &V| match v {
        V::Null => 0,
        V::Text(t) if t.is_empty() => 0,
        V::Bool(_) | V::Num(_) | V::Typed(..) => 1,
        V::Date(_) | V::Ts(_) => 2,
        V::Time(_) => 3,
        V::Text(_) | V::NumText(_) | V::NumError => 4,
    };
    rank(a).cmp(&rank(b)).then_with(|| match (a, b) {
        (V::Text(x) | V::NumText(x), V::Text(y) | V::NumText(y)) => {
            x.trim_start_matches(' ').cmp(y.trim_start_matches(' '))
        }
        _ => compare(a, b).unwrap_or(Ordering::Equal),
    })
}

/// `LIKE`, case-sensitive: `%` any sequence, `_` one character.
fn like(s: &[char], p: &[char]) -> bool {
    let (mut i, mut j) = (0, 0);
    // The last `%` and where its text ends: only that one needs a retry.
    let mut star = None;
    while i < s.len() {
        match (p.get(j), star) {
            (Some('%'), _) => {
                star = Some((j, i));
                j += 1;
            }
            (Some(c), _) if *c == '_' || *c == s[i] => (i, j) = (i + 1, j + 1),
            (_, Some((k, end))) => {
                star = Some((k, end + 1));
                (i, j) = (end + 1, k + 1);
            }
            _ => return false,
        }
    }
    p[j..].iter().all(|c| *c == '%')
}

/// Whether a pattern has a `%` or `_` that no `\` precedes (CAL-D7 R2).
fn wildcard(p: &str) -> bool {
    let mut it = p.chars();
    while let Some(c) = it.next() {
        match c {
            '\\' => _ = it.next(),
            '%' | '_' => return true,
            _ => {}
        }
    }
    false
}

// ----------------------------------------------------------------- lexer

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    /// A name: (text, quoted).
    Id(String, bool),
    Str(String),
    Num(Decimal),
    Sym(&'static str),
    Param,
    /// Not a token: an unclosed quote, an unknown character. The rest of
    /// the query is not read.
    Bad,
    End,
}

struct Token {
    tok: Tok,
    /// Character index in the query.
    pos: usize,
}

const SYMBOLS: &[&str] = &[
    "<>", "!=", "<=", ">=", "||", "=", "<", ">", "+", "-", "*", "/", "(", ")", ",", ".",
];

fn lex(q: &[char]) -> Vec<Token> {
    let (mut out, end) = tokens(q);
    out.push(end);
    out
}

/// The tokens of `q` and the one that ends them.
fn tokens(q: &[char]) -> (Vec<Token>, Token) {
    let bad = |pos| Token { tok: Tok::Bad, pos };
    let mut out = Vec::new();
    let mut i = 0;
    while i < q.len() {
        let c = q[i];
        let start = i;
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        let tok = if c == '\'' || c == '"' {
            let mut s = String::new();
            i += 1;
            loop {
                match q.get(i) {
                    None => return (out, bad(start)),
                    Some(&x) if x == c && q.get(i + 1) == Some(&c) => {
                        s.push(c);
                        i += 2;
                    }
                    Some(&x) if x == c => {
                        i += 1;
                        break;
                    }
                    Some(&x) => {
                        s.push(x);
                        i += 1;
                    }
                }
            }
            if c == '"' {
                Tok::Id(s, true)
            } else {
                Tok::Str(s)
            }
        } else if c.is_ascii_digit() || (c == '.' && q.get(i + 1).is_some_and(char::is_ascii_digit))
        {
            while i < q.len() && (q[i].is_ascii_digit() || q[i] == '.') {
                i += 1;
            }
            if matches!(q.get(i), Some('e' | 'E')) {
                let mut j = i + 1;
                if matches!(q.get(j), Some('+' | '-')) {
                    j += 1;
                }
                if q.get(j).is_some_and(char::is_ascii_digit) {
                    i = j;
                    while q.get(i).is_some_and(char::is_ascii_digit) {
                        i += 1;
                    }
                }
            }
            let text: String = q[start..i].iter().collect();
            match parse_num(&text) {
                Some(d) => Tok::Num(d),
                None => return (out, bad(start)),
            }
        } else if c.is_alphabetic() || c == '_' {
            while i < q.len() && (q[i].is_alphanumeric() || q[i] == '_') {
                i += 1;
            }
            Tok::Id(q[start..i].iter().collect(), false)
        } else if c == '?' {
            i += 1;
            Tok::Param
        } else {
            let rest: String = q[i..q.len().min(i + 2)].iter().collect();
            let Some(s) = SYMBOLS.iter().find(|s| rest.starts_with(**s)) else {
                return (out, bad(start));
            };
            i += s.len();
            Tok::Sym(s)
        };
        out.push(Token { tok, pos: start });
    }
    let end = Token {
        tok: Tok::End,
        pos: q.len(),
    };
    (out, end)
}

// ---------------------------------------------------------------- parser

#[derive(Clone, Copy, Debug, PartialEq)]
enum Op {
    Add,
    Sub,
    Mul,
    Div,
    Cat,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    And,
    Or,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Agg {
    Count,
    Sum,
    Avg,
    Min,
    Max,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Now {
    Date,
    Time,
    Timestamp,
}

#[derive(Clone, Debug, PartialEq)]
enum E {
    Lit(V),
    Param(usize),
    /// A name; `qual` with its position.
    Col {
        qual: Option<(String, usize)>,
        name: String,
        pos: usize,
    },
    /// A resolved column: (scope depth, 0 = this query; index in its row).
    Ref(usize, usize),
    /// An output column (ORDER BY by position or item name).
    Out(usize),
    /// Function, `DISTINCT`, argument (`None` for `*`).
    Agg(Agg, bool, Option<Box<E>>),
    Neg(Box<E>),
    Not(Box<E>),
    Bin(Op, Box<E>, Box<E>),
    /// `IS [NOT] NULL`: (operand, negated).
    IsNull(Box<E>, bool),
    Between(Box<E>, Box<E>, Box<E>, bool),
    In(Box<E>, Vec<E>, bool),
    Like(Box<E>, Box<E>, bool),
    InSub(Box<E>, Box<Query>, bool),
    Exists(Box<Query>),
    /// A scalar subquery.
    Sub(Box<Query>),
    /// (upper-case name, name as written, its position, arguments).
    Func(String, String, usize, Vec<E>),
    /// `CAST (e AS type)`, the type upper-case.
    Cast(Box<E>, String),
    /// `CASE [operand] WHEN … THEN … [ELSE …] END`.
    Case(Option<Box<E>>, Vec<(E, E)>, Option<Box<E>>),
    Now(Now),
}

impl E {
    /// Sub-expressions, subqueries excluded.
    fn children(&mut self) -> Vec<&mut E> {
        match self {
            E::Agg(_, _, Some(a))
            | E::Neg(a)
            | E::Not(a)
            | E::IsNull(a, _)
            | E::InSub(a, _, _)
            | E::Cast(a, _) => vec![&mut **a],
            E::Bin(_, a, b) | E::Like(a, b, _) => vec![&mut **a, &mut **b],
            E::Between(a, b, c, _) => vec![&mut **a, &mut **b, &mut **c],
            E::In(a, l, _) => std::iter::once(&mut **a).chain(l.iter_mut()).collect(),
            E::Func(_, _, _, l) => l.iter_mut().collect(),
            E::Case(op, whens, other) => {
                let mut v: Vec<&mut E> = op.iter_mut().map(|b| &mut **b).collect();
                for (w, t) in whens {
                    v.push(w);
                    v.push(t);
                }
                v.extend(other.iter_mut().map(|b| &mut **b));
                v
            }
            _ => Vec::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Join {
    Cross,
    Inner(E),
    Left(E),
}

#[derive(Clone, Debug, PartialEq)]
struct Src {
    table: String,
    pos: usize,
    alias: Option<String>,
    join: Join,
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Select {
    distinct: bool,
    /// The items as parsed.
    items: Vec<Item>,
    from: Vec<Src>,
    filter: Option<E>,
    group: Vec<E>,
    having: Option<E>,
    // Filled by resolution.
    exprs: Vec<E>,
    /// Each item's alias or column name.
    names: Vec<Option<String>>,
    /// Each source's (offset in a joined row, rows).
    data: Vec<(usize, Vec<Vec<V>>)>,
    width: usize,
    grouped: bool,
    /// The offset of the first item, where FQL0025 points.
    first: usize,
}

/// A `SELECT` item.
#[derive(Clone, Debug, PartialEq)]
enum Item {
    /// `*` or `alias.*`: the qualifier with its position, the item's position.
    All(Option<(String, usize)>, usize),
    /// An expression with its alias.
    Expr(E, Option<String>),
}

#[derive(Clone, Debug, PartialEq)]
struct Query {
    parts: Vec<Select>,
    /// `UNION ALL` before part n + 1.
    all: Vec<bool>,
    order: Vec<(E, bool)>,
    offset: usize,
    fetch: Option<usize>,
}

/// Words that cannot be a column or an alias.
const RESERVED: &[&str] = &[
    "ALL", "AND", "AS", "ASC", "BETWEEN", "BY", "CASE", "CROSS", "DESC", "DISTINCT", "ELSE", "END",
    "ESCAPE", "EXISTS", "FETCH", "FROM", "FULL", "GROUP", "HAVING", "IN", "INNER", "IS", "JOIN",
    "LEFT", "LIKE", "NOT", "NULL", "OFFSET", "ON", "OR", "ORDER", "OUTER", "RIGHT", "SELECT",
    "THEN", "UNION", "WHEN", "WHERE",
];

/// The scalar functions of CAL-41b §2.2 (aggregates, `CAST` and `CASE`
/// aside); any other name called is FQL0030.
const FUNCTIONS: &[&str] = &[
    "ABS",
    "CEILING",
    "CHR",
    "COALESCE",
    "DATEVAL",
    "DAY",
    "DAYNAME",
    "DAYOFWEEK",
    "EXP",
    "FLOOR",
    "HOUR",
    "INT",
    "LEFT",
    "LENGTH",
    "LN",
    "LOG",
    "LOWER",
    "LTRIM",
    "MINUTE",
    "MOD",
    "MONTH",
    "MONTHNAME",
    "NULLIF",
    "NUMVAL",
    "PI",
    "RIGHT",
    "ROUND",
    "RTRIM",
    "SECOND",
    "SIGN",
    "SPACE",
    "SQRT",
    "STRVAL",
    "SUBSTR",
    "SUBSTRING",
    "TRIM",
    "UPPER",
    "YEAR",
];

/// Called as functions, these are syntax errors at their name (CAL-41b
/// §2.3).
const SYNTAX_FUNCTIONS: &[&str] = &["POSITION", "CHAR_LENGTH", "CHARACTER_LENGTH"];

struct Parser {
    toks: Vec<Token>,
    i: usize,
    params: usize,
    /// Expressions open around the one being read.
    depth: usize,
    /// Operators read so far.
    links: usize,
}

/// A query nested deeper than this, or with more operators, is refused:
/// its evaluation would exhaust the stack. As cal01's formulas: 200 and
/// 2 000 (here in the whole query, not in one chain).
const MAX_DEPTH: usize = 200;
const MAX_LINKS: usize = 2000;
/// The longest text `SPACE` gives; NULL past it.
const MAX_SPACES: usize = 1 << 26;

/// A syntax error: (character index, final). A non-final error inside a
/// clause moves to the clause's word.
type P<T> = Result<T, (usize, bool)>;

impl Parser {
    fn peek(&self) -> &Tok {
        &self.toks[self.i].tok
    }
    fn next_tok(&self) -> &Tok {
        &self.toks[(self.i + 1).min(self.toks.len() - 1)].tok
    }
    fn pos(&self) -> usize {
        self.toks[self.i].pos
    }
    fn fail(&self) -> (usize, bool) {
        (self.pos(), false)
    }
    fn bump(&mut self) -> Tok {
        let t = self.toks[self.i].tok.clone();
        if !matches!(t, Tok::End | Tok::Bad) {
            self.i += 1;
        }
        t
    }
    fn is_kw(&self, k: &str) -> bool {
        matches!(self.peek(), Tok::Id(s, false) if s.eq_ignore_ascii_case(k))
    }
    fn kw(&mut self, k: &str) -> bool {
        let yes = self.is_kw(k);
        if yes {
            self.i += 1;
        }
        yes
    }
    fn expect_kw(&mut self, k: &str) -> P<()> {
        if self.kw(k) { Ok(()) } else { Err(self.fail()) }
    }
    fn sym(&mut self, s: &str) -> bool {
        let yes = matches!(self.peek(), Tok::Sym(x) if *x == s);
        if yes {
            self.i += 1;
        }
        yes
    }
    fn expect_sym(&mut self, s: &str) -> P<()> {
        if self.sym(s) {
            Ok(())
        } else {
            Err(self.fail())
        }
    }
    fn reserved_next(&self) -> bool {
        matches!(self.peek(), Tok::Id(s, false) if RESERVED.iter().any(|r| r.eq_ignore_ascii_case(s)))
    }
    /// A name that is not a reserved word.
    fn name(&mut self) -> P<String> {
        match self.peek().clone() {
            Tok::Id(s, q) if q || !self.reserved_next() => {
                self.i += 1;
                Ok(s)
            }
            _ => Err(self.fail()),
        }
    }
    fn count(&mut self) -> P<usize> {
        let p = self.fail();
        match self.bump() {
            Tok::Num(d) => Number::exact(d)
                .ok()
                .filter(|n| n.value().is_integer())
                .and_then(|n| usize::try_from(n.to_i64()?).ok())
                .ok_or(p),
            _ => Err(p),
        }
    }
    /// Runs a clause whose word is at `at`.
    fn clause<T>(&mut self, at: usize, f: impl FnOnce(&mut Self) -> P<T>) -> P<T> {
        f(self).map_err(|(p, fin)| if fin { (p, fin) } else { (at, true) })
    }
    /// `( query )` after the `(`'s position was checked.
    fn subquery(&mut self) -> P<Box<Query>> {
        self.expect_sym("(")?;
        let q = self.query()?;
        self.expect_sym(")")?;
        Ok(Box::new(q))
    }
    fn list<T>(&mut self, mut f: impl FnMut(&mut Self) -> P<T>) -> P<Vec<T>> {
        let mut v = vec![f(self)?];
        while self.sym(",") {
            v.push(f(self)?);
        }
        Ok(v)
    }

    fn query(&mut self) -> P<Query> {
        let mut parts = vec![self.select()?];
        let mut all = Vec::new();
        while self.kw("UNION") {
            all.push(self.kw("ALL"));
            parts.push(self.select()?);
        }
        let mut order = Vec::new();
        let at = self.pos();
        if self.kw("ORDER") {
            order = self.clause(at, |p| {
                p.expect_kw("BY")?;
                p.list(|p| {
                    let e = p.concat()?;
                    let desc = p.kw("DESC");
                    if !desc {
                        p.kw("ASC");
                    }
                    Ok((e, desc))
                })
            })?;
        }
        let mut offset = 0;
        let at = self.pos();
        if self.kw("OFFSET") {
            offset = self.clause(at, Self::count)?;
            if !self.kw("ROWS") {
                self.kw("ROW");
            }
        }
        let mut fetch = None;
        let at = self.pos();
        if self.kw("FETCH") {
            fetch = Some(self.clause(at, |p| {
                if !p.kw("FIRST") {
                    p.expect_kw("NEXT")?;
                }
                let n = p.count()?;
                if !p.kw("ROWS") {
                    p.expect_kw("ROW")?;
                }
                p.expect_kw("ONLY")?;
                Ok(n)
            })?);
        }
        Ok(Query {
            parts,
            all,
            order,
            offset,
            fetch,
        })
    }

    fn select(&mut self) -> P<Select> {
        let at = self.pos();
        self.expect_kw("SELECT")?;
        let mut s = Select::default();
        s.items = self.clause(at, |p| {
            p.distinct_or_all(&mut s.distinct);
            s.first = p.pos();
            p.list(|p| {
                let pos = p.pos();
                if p.sym("*") {
                    return Ok(Item::All(None, pos));
                }
                let star = p.toks.get(p.i + 2).map(|t| &t.tok) == Some(&Tok::Sym("*"));
                if let Tok::Id(q, _) = p.peek().clone()
                    && p.next_tok() == &Tok::Sym(".")
                    && star
                {
                    p.i += 3;
                    return Ok(Item::All(Some((q, pos)), pos));
                }
                let e = p.or()?;
                let alias = if p.kw("AS") { Some(p.name()?) } else { None };
                Ok(Item::Expr(e, alias))
            })
        })?;
        let from = self.pos();
        self.expect_kw("FROM")?;
        loop {
            s.from.push(self.clause(from, |p| p.source(Join::Cross))?);
            loop {
                let left = if self.kw("LEFT") {
                    self.kw("OUTER");
                    true
                } else {
                    self.kw("INNER");
                    false
                };
                let cross = !left && self.kw("CROSS");
                if !self.is_kw("JOIN") {
                    if left || cross {
                        return Err(self.fail());
                    }
                    break;
                }
                let at = self.pos();
                self.i += 1;
                let mut src = self.clause(at, |p| p.source(Join::Cross))?;
                if !cross {
                    let at = self.pos();
                    self.expect_kw("ON")?;
                    let on = self.clause(at, Self::or)?;
                    src.join = if left {
                        Join::Left(on)
                    } else {
                        Join::Inner(on)
                    };
                }
                s.from.push(src);
            }
            if !self.sym(",") {
                break;
            }
        }
        let at = self.pos();
        if self.kw("WHERE") {
            s.filter = Some(self.clause(at, Self::or)?);
        }
        let at = self.pos();
        if self.kw("GROUP") {
            s.group = self.clause(at, |p| {
                p.expect_kw("BY")?;
                p.list(Self::concat)
            })?;
        }
        let at = self.pos();
        if self.kw("HAVING") {
            s.having = Some(self.clause(at, Self::or)?);
        }
        Ok(s)
    }

    fn distinct_or_all(&mut self, distinct: &mut bool) {
        *distinct = self.kw("DISTINCT");
        if !*distinct {
            self.kw("ALL");
        }
    }

    fn source(&mut self, join: Join) -> P<Src> {
        let pos = self.pos();
        let table = self.name()?;
        let alias = if self.kw("AS") || matches!(self.peek(), Tok::Id(..)) && !self.reserved_next()
        {
            Some(self.name()?)
        } else {
            None
        };
        Ok(Src {
            table,
            pos,
            alias,
            join,
        })
    }

    fn or(&mut self) -> P<E> {
        let mut a = self.and()?;
        while self.kw("OR") {
            let b = self.and()?;
            a = self.link(Op::Or, a, b)?;
        }
        Ok(a)
    }
    fn and(&mut self) -> P<E> {
        let mut a = self.not()?;
        while self.kw("AND") {
            let b = self.not()?;
            a = self.link(Op::And, a, b)?;
        }
        Ok(a)
    }
    /// `f` one level deeper, refused past [`MAX_DEPTH`].
    fn deeper(&mut self, f: impl FnOnce(&mut Self) -> P<E>) -> P<E> {
        if self.depth >= MAX_DEPTH {
            return Err((self.pos(), true));
        }
        self.depth += 1;
        let r = f(self);
        self.depth -= 1;
        r
    }
    /// `a op b` in a chain of operators, refused past [`MAX_LINKS`].
    fn link(&mut self, op: Op, a: E, b: E) -> P<E> {
        self.links += 1;
        if self.links > MAX_LINKS {
            return Err((self.pos(), true));
        }
        Ok(E::Bin(op, Box::new(a), Box::new(b)))
    }
    fn not(&mut self) -> P<E> {
        self.deeper(Self::not_in)
    }
    fn not_in(&mut self) -> P<E> {
        if self.kw("NOT") {
            return Ok(E::Not(Box::new(self.not()?)));
        }
        if self.kw("EXISTS") {
            return Ok(E::Exists(self.subquery()?));
        }
        self.predicate()
    }
    fn predicate(&mut self) -> P<E> {
        let a = self.concat()?;
        let b = |e: E| Box::new(e);
        for (s, op) in [
            ("=", Op::Eq),
            ("<>", Op::Ne),
            ("!=", Op::Ne),
            ("<=", Op::Le),
            (">=", Op::Ge),
            ("<", Op::Lt),
            (">", Op::Gt),
        ] {
            if self.sym(s) {
                return Ok(E::Bin(op, b(a), b(self.concat()?)));
            }
        }
        if self.kw("IS") {
            let neg = self.kw("NOT");
            self.expect_kw("NULL")?;
            return Ok(E::IsNull(b(a), neg));
        }
        let neg = self.kw("NOT");
        if self.kw("BETWEEN") {
            let lo = self.concat()?;
            self.expect_kw("AND")?;
            return Ok(E::Between(b(a), b(lo), b(self.concat()?), neg));
        }
        if self.kw("IN") {
            if matches!(self.next_tok(), Tok::Id(s, false) if s.eq_ignore_ascii_case("SELECT")) {
                return Ok(E::InSub(b(a), self.subquery()?, neg));
            }
            self.expect_sym("(")?;
            let list = self.list(Self::concat)?;
            self.expect_sym(")")?;
            return Ok(E::In(b(a), list, neg));
        }
        if self.kw("LIKE") {
            return Ok(E::Like(b(a), b(self.concat()?), neg));
        }
        if neg { Err(self.fail()) } else { Ok(a) }
    }
    fn concat(&mut self) -> P<E> {
        let mut a = self.add()?;
        while self.sym("||") {
            let b = self.add()?;
            a = self.link(Op::Cat, a, b)?;
        }
        Ok(a)
    }
    fn add(&mut self) -> P<E> {
        let mut a = self.mul()?;
        loop {
            let op = if self.sym("+") {
                Op::Add
            } else if self.sym("-") {
                Op::Sub
            } else {
                return Ok(a);
            };
            let b = self.mul()?;
            a = self.link(op, a, b)?;
        }
    }
    fn mul(&mut self) -> P<E> {
        let mut a = self.unary()?;
        loop {
            let op = if self.sym("*") {
                Op::Mul
            } else if self.sym("/") {
                Op::Div
            } else {
                return Ok(a);
            };
            let b = self.unary()?;
            a = self.link(op, a, b)?;
        }
    }
    fn unary(&mut self) -> P<E> {
        self.deeper(Self::unary_in)
    }
    fn unary_in(&mut self) -> P<E> {
        if self.sym("-") {
            return Ok(E::Neg(Box::new(self.unary()?)));
        }
        if self.sym("+") {
            return self.unary();
        }
        self.primary()
    }
    fn case(&mut self) -> P<E> {
        let operand = if self.is_kw("WHEN") {
            None
        } else {
            Some(Box::new(self.concat()?))
        };
        let mut whens = Vec::new();
        while self.kw("WHEN") {
            let w = if operand.is_some() {
                self.concat()?
            } else {
                self.or()?
            };
            self.expect_kw("THEN")?;
            whens.push((w, self.or()?));
        }
        if whens.is_empty() {
            return Err(self.fail());
        }
        let other = if self.kw("ELSE") {
            Some(Box::new(self.or()?))
        } else {
            None
        };
        self.expect_kw("END")?;
        Ok(E::Case(operand, whens, other))
    }
    fn primary(&mut self) -> P<E> {
        let pos = self.pos();
        match self.peek().clone() {
            Tok::Num(d) => {
                self.i += 1;
                Ok(E::Lit(V::Num(d)))
            }
            Tok::Str(s) => {
                self.i += 1;
                Ok(E::Lit(if s.is_empty() { V::Null } else { V::Text(s) }))
            }
            Tok::Param => {
                self.i += 1;
                self.params += 1;
                Ok(E::Param(self.params - 1))
            }
            Tok::Sym("(") => {
                if matches!(self.next_tok(), Tok::Id(s, false) if s.eq_ignore_ascii_case("SELECT"))
                {
                    return Ok(E::Sub(self.subquery()?));
                }
                self.i += 1;
                let e = self.or()?;
                self.expect_sym(")")?;
                Ok(e)
            }
            Tok::Id(s, false) if s.eq_ignore_ascii_case("NULL") => {
                self.i += 1;
                Ok(E::Lit(V::Null))
            }
            Tok::Id(s, false) if s.eq_ignore_ascii_case("CASE") => {
                self.i += 1;
                self.case()
            }
            Tok::Id(s, false)
                if ["DATE", "TIME", "TIMESTAMP"]
                    .iter()
                    .any(|k| k.eq_ignore_ascii_case(&s))
                    && matches!(self.next_tok(), Tok::Str(_)) =>
            {
                self.i += 1;
                let Tok::Str(lit) = self.bump() else {
                    return Err((pos, false));
                };
                temporal(&s.to_ascii_uppercase(), &lit)
                    .map(E::Lit)
                    .ok_or((pos, false))
            }
            Tok::Id(s, false) if self.next_tok() != &Tok::Sym("(") && now_of(&s).is_some() => {
                self.i += 1;
                Ok(E::Now(now_of(&s).unwrap_or(Now::Date)))
            }
            Tok::Id(s, false) if self.next_tok() == &Tok::Sym("(") => self.call(s, pos),
            Tok::Id(..) => {
                let first = self.name()?;
                if self.sym(".") {
                    let at = self.pos();
                    let name = self.name()?;
                    Ok(E::Col {
                        qual: Some((first, pos)),
                        name,
                        pos: at,
                    })
                } else {
                    Ok(E::Col {
                        qual: None,
                        name: first,
                        pos,
                    })
                }
            }
            _ => Err((pos, false)),
        }
    }
    /// `name (` … `)`.
    fn call(&mut self, s: String, pos: usize) -> P<E> {
        let up = s.to_ascii_uppercase();
        if SYNTAX_FUNCTIONS.contains(&up.as_str()) {
            return Err((pos, true));
        }
        self.i += 2;
        let agg = match up.as_str() {
            "COUNT" => Some(Agg::Count),
            "SUM" => Some(Agg::Sum),
            "AVG" => Some(Agg::Avg),
            "MIN" => Some(Agg::Min),
            "MAX" => Some(Agg::Max),
            _ => None,
        };
        let e = if let Some(f) = agg {
            let distinct = self.kw("DISTINCT");
            let arg = if f == Agg::Count && !distinct && self.sym("*") {
                None
            } else {
                Some(Box::new(self.concat()?))
            };
            E::Agg(f, distinct, arg)
        } else if up == "CAST" {
            let e = self.or()?;
            self.expect_kw("AS")?;
            let Tok::Id(ty, false) = self.bump() else {
                return Err((pos, false));
            };
            if self.sym("(") {
                self.list(Self::count)?;
                self.expect_sym(")")?;
            }
            let ty = ty.to_ascii_uppercase();
            if cast(&V::Null, &ty).is_none() {
                return Err((pos, false));
            }
            E::Cast(Box::new(e), ty)
        } else if matches!(self.peek(), Tok::Sym(")")) {
            E::Func(up, s, pos, Vec::new())
        } else {
            E::Func(up, s, pos, self.list(Self::or)?)
        };
        self.expect_sym(")")?;
        Ok(e)
    }
}

fn now_of(s: &str) -> Option<Now> {
    match s.to_ascii_uppercase().as_str() {
        "CURRENT_DATE" => Some(Now::Date),
        "CURRENT_TIME" => Some(Now::Time),
        "CURRENT_TIMESTAMP" => Some(Now::Timestamp),
        _ => None,
    }
}

/// `DATE 'YYYY-MM-DD'`, `TIME 'HH:MM:SS'`, `TIMESTAMP 'YYYY-MM-DD HH:MM:SS'`.
fn temporal(kind: &str, s: &str) -> Option<V> {
    let date = |s: &str| {
        let mut p = s.split('-').map(|x| x.parse::<i64>().ok());
        let (y, m, d) = (p.next()??, p.next()??, p.next()??);
        let ok = p.next().is_none()
            && (1..=12).contains(&m)
            && d >= 1
            && d <= cal15::cal::days_in_month(y, m);
        ok.then(|| cal15::cal::serial(y, m, d))
    };
    let time = |s: &str| {
        let mut p = s.split(':');
        let h = p.next()?.parse::<i128>().ok()?;
        let m = p.next()?.parse::<i128>().ok()?;
        let sec = parse_num(p.next().unwrap_or("0"))?;
        let us = int_of(&sec.mul(&Decimal::from_i64(1_000_000)))?;
        Some((h * 3600 + m * 60) * 1_000_000 + i128::from(us))
    };
    let s = s.trim();
    Some(match kind {
        "DATE" => V::Date(date(s)?),
        "TIME" => V::Time(time(s)?),
        _ => {
            let (d, t) = s.split_once(' ').unwrap_or((s, "0:0:0"));
            V::Ts((i128::from(date(d)?) - 1) * DAY_MICROS + time(t.trim())?)
        }
    })
}

/// `CAST (v AS ty)`; `None` for an unknown type.
fn cast(v: &V, ty: &str) -> Option<V> {
    let kind = match ty {
        "VARCHAR" | "CHAR" | "CHARACTER" | "TEXT" | "LONGVARCHAR" => 0,
        "NUMERIC" | "DECIMAL" | "INT" | "INTEGER" | "SMALLINT" | "FLOAT" | "DOUBLE" | "REAL" => 1,
        "DATE" => 2,
        "TIME" => 3,
        "TIMESTAMP" => 4,
        _ => return None,
    };
    Some(match (kind, v) {
        (_, V::Null) => V::Null,
        (0, v) => V::Text(v.text()),
        (1, v) => v.num().map_or(V::Null, V::Num),
        (2, V::Date(d)) => V::Date(*d),
        (2, V::Ts(us)) => V::Date(ts_date(*us)),
        (3, V::Time(t)) => V::Time(*t),
        (3, V::Ts(us)) => V::Time(us.rem_euclid(DAY_MICROS)),
        (4, V::Ts(us)) => V::Ts(*us),
        (4, V::Date(_)) => V::Ts(v.instant()?),
        (k, V::Text(t)) => temporal(["DATE", "TIME", "TIMESTAMP"][k - 2], t).unwrap_or(V::Null),
        _ => V::Null,
    })
}

// -------------------------------------------------------------- resolver

/// One source in scope: its names (occurrence, alias), columns and offset
/// in the joined row.
struct Binding {
    names: Vec<String>,
    /// Name and data type.
    cols: Vec<(String, String)>,
    offset: usize,
    /// [`ROW_IDS`] follow the columns.
    ids: bool,
}

/// The columns of [`SqlTable::ids`], which `*` leaves out.
const ROW_IDS: [&str; 2] = ["ROWID", "ROWMODID"];

struct Resolver<'a> {
    ctx: &'a dyn Context,
    loc: &'static LocaleElements,
}

fn error(pos: usize, fql: &'static str, message: String) -> SqlError {
    SqlError {
        fql,
        code: 8309,
        line: 1,
        column: pos,
        message,
    }
}

fn syntax(pos: usize) -> SqlError {
    SqlError {
        fql: "FQL0001",
        code: 8310,
        line: 1,
        column: pos + 1,
        message: "There is an error in the syntax of the query.".into(),
    }
}

impl Resolver<'_> {
    fn table(&self, name: &str) -> Option<SqlTable> {
        self.ctx
            .sql_table(name)
            .or_else(|| system_table(name, self.ctx.design()?))
    }

    fn query(&self, q: &mut Query, scopes: &mut Vec<Vec<Binding>>) -> Result<(), SqlError> {
        let single = q.parts.len() == 1;
        for (i, s) in q.parts.iter_mut().enumerate() {
            let order = if single && i == 0 {
                Some(&mut q.order)
            } else {
                None
            };
            self.select(s, order, scopes)?;
        }
        if !single {
            let first = &q.parts[0];
            for (e, _) in &mut q.order {
                *e = out_of(e, &first.names, first.exprs.len())?.ok_or_else(|| match e {
                    E::Col { name, pos, .. } => unknown_column(*pos, name),
                    _ => syntax(0),
                })?;
            }
        }
        Ok(())
    }

    fn select(
        &self,
        s: &mut Select,
        order: Option<&mut Vec<(E, bool)>>,
        scopes: &mut Vec<Vec<Binding>>,
    ) -> Result<(), SqlError> {
        let mut level = Vec::new();
        for src in &s.from {
            let Some(t) = self.table(&src.table) else {
                let message = format!("The table named \"{}\" does not exist.", src.table);
                return Err(error(src.pos, "FQL0002", message));
            };
            let mut rows: Vec<Vec<V>> = t
                .rows
                .iter()
                .map(|r| {
                    r.iter()
                        .zip(&t.columns)
                        .map(|(v, (_, ty))| V::from_value(v, ty, self.loc))
                        .collect()
                })
                .collect();
            for (row, ids) in rows.iter_mut().zip(t.ids.iter().flatten()) {
                row.extend(ids.map(|n| V::Num(Decimal::from_i64(n as i64))));
            }
            s.data.push((s.width, rows));
            level.push(Binding {
                names: std::iter::once(src.table.clone())
                    .chain(src.alias.clone())
                    .collect(),
                cols: t.columns.clone(),
                offset: s.width,
                ids: t.ids.is_some(),
            });
            s.width += t.columns.len() + t.ids.map_or(0, |_| ROW_IDS.len());
        }
        // The first column outside an aggregate, for the GROUP BY check.
        let mut bare = None;
        for item in std::mem::take(&mut s.items) {
            match item {
                Item::All(qual, pos) => {
                    bare = bare.or(Some(pos));
                    let named = |b: &&Binding| {
                        qual.as_ref()
                            .is_none_or(|(q, _)| b.names.iter().any(|n| n.eq_ignore_ascii_case(q)))
                    };
                    if let Some((q, at)) = &qual
                        && !level.iter().any(|b| named(&b))
                    {
                        // 🔸 An unknown qualifier before `.*`: FQL0002 at it.
                        let message = format!("The table named \"{q}\" does not exist.");
                        return Err(error(*at, "FQL0002", message));
                    }
                    for b in level.iter().filter(named) {
                        for (i, (c, _)) in b.cols.iter().enumerate() {
                            s.exprs.push(E::Ref(0, b.offset + i));
                            s.names.push(Some(c.clone()));
                        }
                    }
                }
                Item::Expr(mut e, alias) => {
                    bare = bare.or_else(|| bare_column(&mut e));
                    s.names.push(alias.or_else(|| match &e {
                        E::Col { name, .. } => Some(name.clone()),
                        _ => None,
                    }));
                    s.exprs.push(e);
                }
            }
        }
        bare = bare.or_else(|| s.having.as_mut().and_then(bare_column));
        scopes.push(level);
        let r = self.clauses(s, order, scopes);
        scopes.pop();
        r?;
        // CAL-41b v1.2 §2.7: a column next to an aggregate without GROUP
        // BY is FQL0025 at the first SELECT item, whichever column is at
        // fault. 🔸 A correlated outer column counts too; after DISTINCT
        // the first item is the one after it; with a GROUP BY nothing is
        // checked.
        if bare.is_some() && s.grouped && s.group.is_empty() {
            return Err(error(s.first, "FQL0025", NOT_GROUPED.into()));
        }
        Ok(())
    }

    fn clauses(
        &self,
        s: &mut Select,
        order: Option<&mut Vec<(E, bool)>>,
        scopes: &mut Vec<Vec<Binding>>,
    ) -> Result<(), SqlError> {
        for src in &mut s.from {
            if let Join::Inner(e) | Join::Left(e) = &mut src.join {
                self.expr(e, scopes)?;
            }
        }
        let mut grouped = !s.group.is_empty();
        for e in &mut s.exprs {
            grouped |= self.expr(e, scopes)?;
        }
        if let Some(e) = &mut s.filter {
            self.expr(e, scopes)?;
        }
        for e in &mut s.group {
            self.expr(e, scopes)?;
        }
        if let Some(e) = &mut s.having {
            grouped |= self.expr(e, scopes)?;
        }
        for (e, _) in order.into_iter().flatten() {
            if let Some(o) = out_of(e, &s.names, s.exprs.len())? {
                *e = o;
            } else {
                grouped |= self.expr(e, scopes)?;
            }
        }
        s.grouped = grouped;
        Ok(())
    }

    /// Resolves names in `e`; whether it holds an aggregate of this query.
    fn expr(&self, e: &mut E, scopes: &mut Vec<Vec<Binding>>) -> Result<bool, SqlError> {
        match e {
            E::Col { qual, name, pos } => {
                *e = lookup(scopes, qual.as_ref(), name, *pos)?.ok_or_else(|| match qual {
                    Some((q, at)) => {
                        let message =
                            format!("The column named \"{name}\" does not exist in table \"{q}\".");
                        error(*at, "FQL0009", message)
                    }
                    None => unknown_column(*pos, name),
                })?;
                return Ok(false);
            }
            E::Func(up, name, pos, _) if !FUNCTIONS.contains(&up.as_str()) => {
                let message = format!("\"{name}\" is an invalid function.");
                return Err(error(*pos, "FQL0030", message));
            }
            E::Exists(q) | E::Sub(q) => {
                self.query(q, scopes)?;
                return Ok(false);
            }
            E::InSub(_, q, _) => self.query(q, scopes)?,
            _ => {}
        }
        let mut agg = matches!(e, E::Agg(..));
        for c in e.children() {
            agg |= self.expr(c, scopes)?;
        }
        // REC-06 §2.2, V15; 🔸 its number and place (CAL-D7 R21).
        if let E::Func(up, _, pos, args) = &*e
            && up == "LENGTH"
            && let Some(E::Ref(depth, i)) = args.first()
            && let Some(level) = scopes.iter().rev().nth(*depth)
            && level.iter().any(|b| {
                i.checked_sub(b.offset)
                    .and_then(|i| b.cols.get(i))
                    .is_some_and(|(_, ty)| ty == "Number" || ty == NUMBER_RESULT)
            })
        {
            let message =
                "Parameter number 1 to the function \"LENGTH\" is not of the correct type.";
            return Err(error(*pos, "FQL0021", message.into()));
        }
        Ok(agg)
    }
}

const NOT_GROUPED: &str = "All non-aggregated column references in the SELECT list and HAVING clause must be in the GROUP BY clause.";

/// The position of the first column of `e` outside an aggregate (its
/// qualifier's when qualified), subqueries aside.
fn bare_column(e: &mut E) -> Option<usize> {
    match e {
        E::Agg(..) => None,
        E::Col { qual, pos, .. } => Some(qual.as_ref().map_or(*pos, |q| q.1)),
        e => e.children().into_iter().find_map(bare_column),
    }
}

fn unknown_column(pos: usize, name: &str) -> SqlError {
    let message = format!(
        "The column named \"{name}\" does not exist in any table in the column reference's scope."
    );
    error(pos, "FQL0007", message)
}

/// `ORDER BY` a position or an item name: the output column.
fn out_of(e: &E, names: &[Option<String>], n: usize) -> Result<Option<E>, SqlError> {
    match e {
        E::Lit(V::Num(d)) if d.is_integer() => {
            // 🔸 A position beyond the items: a syntax error at 1:1.
            let i = int_of(d)
                .and_then(|i| usize::try_from(i).ok())
                .filter(|i| (1..=n).contains(i))
                .ok_or_else(|| syntax(0))?;
            Ok(Some(E::Out(i - 1)))
        }
        E::Col {
            qual: None, name, ..
        } => Ok(names
            .iter()
            .position(|a| a.as_deref().is_some_and(|a| a.eq_ignore_ascii_case(name)))
            .map(E::Out)),
        _ => Ok(None),
    }
}

/// A column: the innermost scope that has it, a field before one of
/// [`ROW_IDS`].
fn lookup(
    scopes: &[Vec<Binding>],
    qual: Option<&(String, usize)>,
    name: &str,
    pos: usize,
) -> Result<Option<E>, SqlError> {
    let same = |n: &str| n.eq_ignore_ascii_case(name);
    for (depth, level) in scopes.iter().rev().enumerate() {
        let named = |b: &&Binding| {
            qual.is_none_or(|(q, _)| b.names.iter().any(|n| n.eq_ignore_ascii_case(q)))
        };
        for b in level.iter().filter(named) {
            if let Some(i) = b.cols.iter().position(|(c, _)| same(c)) {
                return Ok(Some(E::Ref(depth, b.offset + i)));
            }
        }
        let Some(id) = ROW_IDS.iter().position(|n| same(n)) else {
            continue;
        };
        if let Some(b) = level.iter().filter(named).find(|b| b.ids) {
            if qual.is_none() && level.len() > 1 {
                // 🔸 The position, and the second one's text.
                let message = format!(
                    "A reference to {} must be qualified if more than one table is present in the query.",
                    ROW_IDS[id]
                );
                return Err(error(pos, ["FQL0024", "FQL0006"][id], message));
            }
            return Ok(Some(E::Ref(depth, b.offset + b.cols.len() + id)));
        }
    }
    Ok(None)
}

// --------------------------------------------------------- system tables

/// `FieldType` (CAL-41b §2.5).
fn sql_type(data_type: &str) -> &'static str {
    match data_type {
        "Number" => "decimal",
        "Date" => "date",
        "Time" => "time",
        "Timestamp" => "timestamp",
        "Container" => "binary",
        _ => "varchar",
    }
}

/// `FieldClass` (CAL-41b §2.5).
fn field_class(kind: &str) -> &'static str {
    match kind {
        "StoredCalc" | "UnstoredCalc" => "Calculated",
        "Summary" => "Summary",
        _ => "Normal",
    }
}

/// `FileMaker_Tables`, `FileMaker_Fields`, `FileMaker_BaseTables` and
/// `FileMaker_BaseTableFields` (CAL-41b §2.5).
fn system_table(name: &str, d: &dyn Design) -> Option<SqlTable> {
    let num = |x: u32| Value::number(Number::from_i64(i64::from(x)));
    let text = |s: &str| Value::Text(s.into());
    let columns = |names: &[&str], numbers: &[usize]| {
        names
            .iter()
            .enumerate()
            .map(|(i, n)| {
                let ty = if numbers.contains(&i) {
                    "Number"
                } else {
                    "Text"
                };
                ((*n).to_string(), ty.to_string())
            })
            .collect()
    };
    let tables = d.tables();
    let base_name = |id: u32| {
        tables
            .iter()
            .find(|t| t.id == id)
            .map_or(String::new(), |t| t.name.clone())
    };
    let mut occs: Vec<_> = d
        .occurrences()
        .into_iter()
        .filter(|o| o.file.is_empty())
        .collect();
    occs.sort_by_key(|o| o.name.to_lowercase());
    let fields = |table: u32| {
        let mut f: Vec<Field> = d.fields(table);
        f.sort_by_key(|f| f.id);
        f
    };
    let field_row = |owner: &str, table: u32, f: &Field| {
        vec![
            text(owner),
            text(&f.name),
            text(sql_type(&f.data_type)),
            num(f.id),
            text(field_class(&f.kind)),
            num(f.repetitions.max(1)),
            num(d.mod_count(table, Some(f.id))),
        ]
    };
    let field_names = |first: &'static str| {
        [
            first,
            "FieldName",
            "FieldType",
            "FieldId",
            "FieldClass",
            "FieldReps",
            "ModCount",
        ]
    };
    let file = d.file_name();
    Some(match name.to_ascii_lowercase().as_str() {
        "filemaker_tables" => SqlTable {
            ids: None,
            columns: columns(
                &[
                    "TableName",
                    "TableId",
                    "BaseTableName",
                    "BaseFileName",
                    "ModCount",
                ],
                &[1, 4],
            ),
            rows: occs
                .iter()
                .map(|o| {
                    vec![
                        text(&o.name),
                        num(o.id),
                        text(&base_name(o.table)),
                        text(&file),
                        num(d.mod_count(o.table, None)),
                    ]
                })
                .collect(),
        },
        "filemaker_fields" => SqlTable {
            ids: None,
            columns: columns(&field_names("TableName"), &[3, 5, 6]),
            rows: occs
                .iter()
                .flat_map(|o| {
                    fields(o.table)
                        .iter()
                        .map(|f| field_row(&o.name, o.table, f))
                        .collect::<Vec<_>>()
                })
                .collect(),
        },
        "filemaker_basetables" => SqlTable {
            ids: None,
            columns: columns(
                &["BaseTableName", "BaseTableId", "Source", "ModCount"],
                &[1, 3],
            ),
            rows: tables
                .iter()
                .map(|t| {
                    vec![
                        text(&t.name),
                        num(t.id),
                        text("<Internal>"),
                        num(d.mod_count(t.id, None)),
                    ]
                })
                .collect(),
        },
        "filemaker_basetablefields" => SqlTable {
            ids: None,
            columns: columns(&field_names("BaseTableName"), &[3, 5, 6]),
            rows: tables
                .iter()
                .flat_map(|t| {
                    fields(t.id)
                        .iter()
                        .map(|f| field_row(&t.name, t.id, f))
                        .collect::<Vec<_>>()
                })
                .collect(),
        },
        "filemaker_valuelists" => {
            let mut lists = d.value_lists();
            lists.sort_by_key(|(_, n)| n.to_lowercase());
            SqlTable {
                ids: None,
                columns: columns(
                    &["ValueListName", "ValueListId", "Source", "ModCount"],
                    &[1, 3],
                ),
                // 🔸 ModCount: 0 on every list observed, what it counts unknown.
                rows: lists
                    .iter()
                    .map(|(id, n)| vec![text(n), num(*id), text(&d.value_list_source(*id)), num(0)])
                    .collect(),
            }
        }
        _ => return None,
    })
}

// -------------------------------------------------------------- executor

struct Run<'a> {
    params: &'a [V],
    /// `CURRENT_TIMESTAMP`, microseconds.
    now: i128,
    /// The day and month names (CAL-41b §2.2: the application's language).
    names: &'static LocaleElements,
}

type Outer<'a> = [&'a [V]];

impl Run<'_> {
    fn query(&self, q: &Query, outer: &Outer) -> Vec<Vec<V>> {
        let single = q.parts.len() == 1;
        let mut rows: Vec<(Vec<V>, Vec<V>)> = Vec::new();
        for s in &q.parts {
            let mut r = self.select(s, single.then_some(&q.order[..]), outer);
            if s.distinct {
                dedupe(&mut r);
            }
            rows.extend(r);
        }
        if !single {
            if q.all.iter().any(|a| !a) {
                dedupe(&mut rows);
            }
            for (vals, keys) in &mut rows {
                *keys = q
                    .order
                    .iter()
                    .map(|(e, _)| match e {
                        E::Out(i) => vals.get(*i).cloned().unwrap_or(V::Null),
                        _ => V::Null,
                    })
                    .collect();
            }
        }
        rows.sort_by(|(_, a), (_, b)| {
            a.iter()
                .zip(b)
                .zip(&q.order)
                .map(|((x, y), (_, desc))| {
                    let o = sort_cmp(x, y);
                    if *desc { o.reverse() } else { o }
                })
                .find(|o| o.is_ne())
                .unwrap_or(Ordering::Equal)
        });
        rows.into_iter()
            .skip(q.offset)
            .take(q.fetch.unwrap_or(usize::MAX))
            .map(|(v, _)| v)
            .collect()
    }

    /// The joined rows of `s`'s sources.
    fn join(&self, s: &Select, outer: &Outer) -> Vec<Vec<V>> {
        let mut rows = vec![vec![V::Null; s.width]];
        for (src, (offset, data)) in s.from.iter().zip(&s.data) {
            let mut next = Vec::new();
            for l in rows {
                let mut matched = false;
                for r in data {
                    let mut row = l.clone();
                    row[*offset..offset + r.len()].clone_from_slice(r);
                    let keep = match &src.join {
                        Join::Cross => true,
                        Join::Inner(on) | Join::Left(on) => {
                            self.eval(on, std::slice::from_ref(&row), &[0], outer) == V::Bool(true)
                        }
                    };
                    if keep {
                        matched = true;
                        next.push(row);
                    }
                }
                if !matched && matches!(src.join, Join::Left(_)) {
                    next.push(l);
                }
            }
            rows = next;
        }
        rows
    }

    /// (values, sort keys) of each output row of `s`.
    fn select(
        &self,
        s: &Select,
        order: Option<&[(E, bool)]>,
        outer: &Outer,
    ) -> Vec<(Vec<V>, Vec<V>)> {
        let rows = self.join(s, outer);
        let holds = |e: &Option<E>, set: &[usize]| {
            e.as_ref()
                .is_none_or(|e| self.eval(e, &rows, set, outer) == V::Bool(true))
        };
        let kept: Vec<usize> = (0..rows.len())
            .filter(|&r| holds(&s.filter, &[r]))
            .collect();
        let mut sets: Vec<Vec<usize>> = if !s.grouped {
            kept.into_iter().map(|r| vec![r]).collect()
        } else if s.group.is_empty() {
            vec![kept]
        } else {
            // Groups by key, in key order (the empty group first).
            let key = |r: usize| -> Vec<V> {
                s.group
                    .iter()
                    .map(|g| self.eval(g, &rows, &[r], outer))
                    .collect()
            };
            let mut groups: Vec<(Vec<V>, Vec<usize>)> = Vec::new();
            let mut at = HashMap::new();
            for r in kept {
                let k = key(r);
                let ks: Vec<_> = k.iter().map(V::key).collect();
                let i = *at.entry(ks).or_insert(groups.len());
                match groups.get_mut(i) {
                    Some((_, set)) => set.push(r),
                    None => groups.push((k, vec![r])),
                }
            }
            groups.sort_by(|(a, _), (b, _)| {
                a.iter()
                    .zip(b)
                    .map(|(x, y)| sort_cmp(x, y))
                    .find(|o| o.is_ne())
                    .unwrap_or(Ordering::Equal)
            });
            groups.into_iter().map(|(_, s)| s).collect()
        };
        sets.retain(|set| holds(&s.having, set));
        sets.iter()
            .map(|set| {
                let vals: Vec<V> = s
                    .exprs
                    .iter()
                    .map(|e| self.eval(e, &rows, set, outer))
                    .collect();
                let keys = order
                    .unwrap_or_default()
                    .iter()
                    .map(|(e, _)| match e {
                        E::Out(i) => vals.get(*i).cloned().unwrap_or(V::Null),
                        e => self.eval(e, &rows, set, outer),
                    })
                    .collect();
                (vals, keys)
            })
            .collect()
    }

    /// `e` over a set of rows: a column reads the first, an aggregate all.
    fn eval(&self, e: &E, rows: &[Vec<V>], set: &[usize], outer: &Outer) -> V {
        let truth = |v: &V| match v {
            V::Null => None,
            V::Bool(b) => Some(*b),
            v => Some(v.num().is_some_and(|d| !d.is_zero())),
        };
        let bool_or_null = |b: Option<bool>| b.map_or(V::Null, V::Bool);
        let ev = |e: &E| self.eval(e, rows, set, outer);
        let column = |depth: usize, i: usize| {
            let row = match depth {
                0 => set.first().map(|&r| &rows[r][..]),
                d => outer.len().checked_sub(d).map(|o| outer[o]),
            };
            row.and_then(|r| r.get(i)).cloned().unwrap_or(V::Null)
        };
        // A subquery sees the current row.
        let sub = |q: &Query| {
            let mut env = outer.to_vec();
            env.push(set.first().map_or(&[][..], |&r| &rows[r][..]));
            self.query(q, &env)
        };
        match e {
            E::Lit(v) => v.clone(),
            E::Param(i) => self.params.get(*i).cloned().unwrap_or(V::Null),
            E::Col { .. } | E::Out(_) => V::Null,
            E::Ref(d, i) => column(*d, *i).plain(),
            E::Agg(f, distinct, arg) => {
                self.aggregate(*f, *distinct, arg.as_deref(), rows, set, outer)
            }
            E::Neg(a) => match ev(a) {
                V::Num(x) => V::Num(x.neg()),
                v => v.num().map_or(V::Null, |x| V::Num(x.neg())),
            },
            E::Not(a) => bool_or_null(truth(&ev(a)).map(|b| !b)),
            E::Bin(Op::And, a, b) => match (truth(&ev(a)), truth(&ev(b))) {
                (Some(false), _) | (_, Some(false)) => V::Bool(false),
                (Some(true), Some(true)) => V::Bool(true),
                _ => V::Null,
            },
            E::Bin(Op::Or, a, b) => match (truth(&ev(a)), truth(&ev(b))) {
                (Some(true), _) | (_, Some(true)) => V::Bool(true),
                (Some(false), Some(false)) => V::Bool(false),
                _ => V::Null,
            },
            E::Bin(Op::Cat, a, b) => V::Text(ev(a).out() + &ev(b).out()),
            E::Bin(op, a, b) => {
                let (a, b) = (ev(a), ev(b));
                if let Some(t) = text_arith(*op, &a, &b) {
                    return t;
                }
                if a.is_null() || b.is_null() {
                    return V::Null;
                }
                let c = compare(&a, &b);
                let cmp = |f: fn(Ordering) -> bool| bool_or_null(c.map(f));
                match op {
                    Op::Eq => cmp(|o| o.is_eq()),
                    Op::Ne => cmp(|o| o.is_ne()),
                    Op::Lt => cmp(|o| o.is_lt()),
                    Op::Le => cmp(|o| o.is_le()),
                    Op::Gt => cmp(|o| o.is_gt()),
                    Op::Ge => cmp(|o| o.is_ge()),
                    _ => arith(*op, &a, &b),
                }
            }
            E::IsNull(a, neg) => V::Bool(ev(a).is_null() != *neg),
            E::Between(a, lo, hi, neg) => {
                let v = ev(a);
                let ge = compare(&v, &ev(lo)).map(|o| o.is_ge());
                let le = compare(&v, &ev(hi)).map(|o| o.is_le());
                let r = match (ge, le) {
                    (Some(false), _) | (_, Some(false)) => Some(false),
                    (Some(true), Some(true)) => Some(true),
                    _ => None,
                };
                bool_or_null(if v.is_null() {
                    None
                } else {
                    r.map(|b| b != *neg)
                })
            }
            E::In(a, list, neg) => {
                let v = ev(a);
                let list: Vec<V> = list.iter().map(ev).collect();
                in_list(&v, &list, *neg)
            }
            E::InSub(a, q, neg) => {
                let v = ev(a);
                let list: Vec<V> = sub(q)
                    .into_iter()
                    .map(|r| r.into_iter().next().unwrap_or(V::Null))
                    .collect();
                in_list(&v, &list, *neg)
            }
            E::Exists(q) => V::Bool(!sub(q).is_empty()),
            E::Sub(q) => sub(q)
                .into_iter()
                .next()
                .and_then(|r| r.into_iter().next())
                .unwrap_or(V::Null),
            E::Like(a, pattern, neg) => {
                let (v, p) = (ev(a), ev(pattern));
                if v.is_null() || p.is_null() {
                    // CAL-D7 R4: `NOT LIKE` finds empty values, unless its
                    // pattern is written without wildcard (then it is `<>`).
                    return match &**pattern {
                        E::Lit(p) if !wildcard(&p.out()) => V::Null,
                        _ => V::Bool(*neg),
                    };
                }
                let s: Vec<char> = v.out().chars().collect();
                let p: Vec<char> = p.out().chars().collect();
                V::Bool(like(&s, &p) != *neg)
            }
            E::Func(up, _, _, args) => {
                let args: Vec<V> = args.iter().map(ev).collect();
                function(up, &args, self.names)
            }
            E::Cast(a, ty) => {
                let v = match &**a {
                    E::Ref(d, i) => column(*d, *i),
                    a => ev(a),
                };
                cast(&v, ty).unwrap_or(V::Null)
            }
            E::Case(operand, whens, other) => {
                let op = operand.as_deref().map(ev);
                for (w, t) in whens {
                    let hit = match &op {
                        Some(o) => compare(o, &ev(w)) == Some(Ordering::Equal) && !o.is_null(),
                        None => truth(&ev(w)) == Some(true),
                    };
                    if hit {
                        return ev(t);
                    }
                }
                other.as_deref().map_or(V::Null, ev)
            }
            E::Now(Now::Timestamp) => V::Ts(self.now),
            E::Now(Now::Date) => V::Date(ts_date(self.now)),
            E::Now(Now::Time) => V::Time(self.now.rem_euclid(DAY_MICROS)),
        }
    }

    fn aggregate(
        &self,
        f: Agg,
        distinct: bool,
        arg: Option<&E>,
        rows: &[Vec<V>],
        set: &[usize],
        outer: &Outer,
    ) -> V {
        let Some(arg) = arg else {
            return V::Num(Decimal::from_i64(set.len() as i64));
        };
        let mut vals: Vec<V> = set
            .iter()
            .map(|&r| self.eval(arg, rows, &[r], outer))
            .filter(|v| !v.is_null())
            .collect();
        if distinct {
            let mut seen = Vec::new();
            vals.retain(|v| {
                let k = v.key();
                let new = !seen.contains(&k);
                seen.push(k);
                new
            });
        }
        let nums: Vec<Decimal> = vals.iter().filter_map(V::num).collect();
        let sum = || nums.iter().fold(Decimal::zero(), |a, b| a.add(b));
        match f {
            Agg::Count => V::Num(Decimal::from_i64(vals.len() as i64)),
            Agg::Sum | Agg::Avg if vals.contains(&V::NumError) => V::NumError,
            _ if matches!(f, Agg::Sum | Agg::Avg) && nums.is_empty() => V::Null,
            Agg::Sum => V::Num(sum()),
            Agg::Avg => divide(&sum(), &Decimal::from_i64(nums.len() as i64)),
            Agg::Min | Agg::Max => {
                vals.retain(|v| !matches!(v, V::NumText(_) | V::NumError));
                if vals.iter().any(|v| matches!(v, V::Num(_))) {
                    vals.retain(|v| matches!(v, V::Num(_)));
                }
                let best = if f == Agg::Min {
                    vals.into_iter().min_by(sort_cmp)
                } else {
                    vals.into_iter().max_by(sort_cmp)
                };
                best.unwrap_or(V::Null)
            }
        }
    }
}

/// CAL-D7 R5: an empty element makes `NOT IN` unknown, and nothing is in an
/// empty list, not even an empty value.
// ponytail: a text without a number, in a number column, is no empty
// element yet (V104, to confirm).
fn in_list(v: &V, list: &[V], neg: bool) -> V {
    let found = |x: &V| !x.is_null() && compare(v, x) == Some(Ordering::Equal);
    if list.is_empty() {
        V::Bool(neg)
    } else if v.is_null() {
        V::Null
    } else if list.iter().any(found) {
        V::Bool(!neg)
    } else if list.iter().any(V::is_null) {
        V::Null
    } else {
        V::Bool(neg)
    }
}

/// Keeps the first row of each distinct set of values.
fn dedupe(rows: &mut Vec<(Vec<V>, Vec<V>)>) {
    let mut seen = HashSet::new();
    rows.retain(|(vals, _)| seen.insert(vals.iter().map(V::key).collect::<Vec<_>>()));
}

/// A number rounded to 16 decimals (CAL-41a §2.3, CAL-41b §2.2).
fn rounded(n: Result<Number, cal02::CalcError>) -> V {
    n.map_or(V::Null, |n| V::Num(n.value().round(16)))
}

/// A quotient with 16 decimals (`1/3`, `AVG`); NULL for 0.
fn divide(a: &Decimal, b: &Decimal) -> V {
    let q = Number::exact(a.clone())
        .and_then(|a| a.div(&Number::exact(b.clone())?, &cal02::Context::default()));
    q.map_or(V::Null, |n| V::Num(n.visible()))
}

/// CAL-41b §2.7: `+` between texts concatenates, `-` too but moves the
/// left text's trailing spaces to the end; an empty value is `''` here.
/// `None` unless one side is text and the other text or empty.
fn text_arith(op: Op, a: &V, b: &V) -> Option<V> {
    let texty = |v: &V| matches!(v, V::Text(_) | V::Null);
    let one_text = matches!(a, V::Text(_)) || matches!(b, V::Text(_));
    if !matches!(op, Op::Add | Op::Sub) || !texty(a) || !texty(b) || !one_text {
        return None;
    }
    let (l, r) = (a.out(), b.out());
    Some(V::Text(if op == Op::Add {
        l + &r
    } else {
        let kept = l.trim_end_matches(' ');
        format!("{kept}{r}{}", &l[kept.len()..])
    }))
}

/// Date ± days, timestamp / time ± seconds, differences (CAL-41b §2.4),
/// else numbers.
fn arith(op: Op, a: &V, b: &V) -> V {
    let micros = |d: &Decimal| int_of(&d.mul(&Decimal::from_i64(1_000_000))).map(i128::from);
    let sign = if op == Op::Sub { -1 } else { 1 };
    match (op, a, b) {
        (Op::Add | Op::Sub, V::Date(d), n) | (Op::Add, n, V::Date(d)) if n.num().is_some() => {
            int_of(&n.num().unwrap_or_else(Decimal::zero))
                .map_or(V::Null, |n| V::Date(d + sign * n))
        }
        (Op::Add | Op::Sub, V::Ts(t), n) | (Op::Add, n, V::Ts(t)) if n.num().is_some() => {
            micros(&n.num().unwrap_or_else(Decimal::zero))
                .map_or(V::Null, |n| V::Ts(t + i128::from(sign) * n))
        }
        (Op::Add | Op::Sub, V::Time(t), n) | (Op::Add, n, V::Time(t)) if n.num().is_some() => {
            micros(&n.num().unwrap_or_else(Decimal::zero))
                .map_or(V::Null, |n| V::Time(t + i128::from(sign) * n))
        }
        (Op::Sub, V::Date(x), V::Date(y)) => V::Num(Decimal::from_i64(x - y)),
        (Op::Sub, V::Ts(x), V::Ts(y)) | (Op::Sub, V::Time(x), V::Time(y)) => V::Time(x - y),
        _ => {
            let (Some(x), Some(y)) = (a.num(), b.num()) else {
                return V::Null;
            };
            match op {
                Op::Add => V::Num(x.add(&y)),
                Op::Sub => V::Num(x.sub(&y)),
                Op::Mul => V::Num(x.mul(&y)),
                _ => divide(&x, &y),
            }
        }
    }
}

/// The scalar functions (CAL-41b §2.2), arguments evaluated.
fn function(name: &str, a: &[V], names: &LocaleElements) -> V {
    match name {
        "COALESCE" => return a.iter().find(|v| !v.is_null()).cloned().unwrap_or(V::Null),
        "NULLIF" => {
            let (x, y) = (a.first().cloned().unwrap_or(V::Null), a.get(1));
            return match y {
                Some(y) if compare(&x, y) == Some(Ordering::Equal) => V::Null,
                _ => x,
            };
        }
        "PI" => return rounded(Ok(Number::pi(&cal02::Context::default()))),
        _ => {}
    }
    if a.is_empty() || a.iter().any(V::is_null) {
        return V::Null;
    }
    let ctx = cal02::Context::default();
    let text = a[0].text();
    let chars: Vec<char> = text.chars().collect();
    let int = |i: usize| a.get(i).and_then(V::num).as_ref().and_then(int_of);
    let num = |i: usize| a.get(i).and_then(V::num);
    let number = |i: usize| num(i).and_then(|d| Number::exact(d).ok());
    let count = |n: i64| V::Num(Decimal::from_i64(n));
    let date = || match a[0] {
        V::Date(d) => Some(d),
        V::Ts(us) => Some(ts_date(us)),
        _ => None,
    };
    let secs = || match a[0] {
        V::Time(us) => Some(us.div_euclid(1_000_000)),
        V::Ts(us) => Some(us.rem_euclid(DAY_MICROS) / 1_000_000),
        _ => None,
    };
    let take = |skip: usize, n: usize| V::Text(chars.iter().skip(skip).take(n).collect());
    let r = match name {
        "UPPER" => Some(V::Text(text.to_uppercase())),
        "LOWER" => Some(V::Text(text.to_lowercase())),
        "LENGTH" => Some(count(chars.len() as i64)),
        "SUBSTRING" | "SUBSTR" => int(1).map(|s| {
            let start = usize::try_from(s.max(1) - 1).unwrap_or(0);
            let n = int(2).map_or(usize::MAX, |n| usize::try_from(n).unwrap_or(0));
            take(start, n)
        }),
        "LEFT" => int(1).map(|n| take(0, usize::try_from(n).unwrap_or(0))),
        "RIGHT" => int(1).map(|n| {
            let n = usize::try_from(n).unwrap_or(0).min(chars.len());
            take(chars.len() - n, n)
        }),
        "TRIM" => Some(V::Text(text.trim_matches(' ').into())),
        "LTRIM" => Some(V::Text(text.trim_start_matches(' ').into())),
        "RTRIM" => Some(V::Text(text.trim_end_matches(' ').into())),
        "CHR" => int(0)
            .and_then(|n| char::from_u32(u32::try_from(n).ok()?))
            .map(|c| V::Text(c.into())),
        "SPACE" => int(0)
            .map(|n| usize::try_from(n).unwrap_or(0))
            .filter(|n| *n <= MAX_SPACES)
            .map(|n| V::Text(" ".repeat(n))),
        "ABS" => num(0).map(|x| V::Num(x.abs())),
        "SIGN" => num(0).map(|x| {
            count(if x.is_zero() {
                0
            } else if x.is_negative() {
                -1
            } else {
                1
            })
        }),
        "ROUND" => num(0).map(|x| V::Num(x.round(int(1).unwrap_or(0)))),
        "FLOOR" => num(0).map(|x| V::Num(x.floor())),
        "CEILING" => number(0).map(|x| V::Num(x.ceiling().value().clone())),
        "INT" => num(0).map(|x| V::Num(x.trunc(0))),
        "MOD" => number(0).zip(number(1)).map(|(x, y)| rounded(x.modulo(&y))),
        "SQRT" => number(0).map(|x| rounded(x.sqrt(&ctx))),
        "EXP" => number(0).map(|x| rounded(x.exp(&ctx))),
        "LN" => number(0).map(|x| rounded(x.ln(&ctx))),
        "LOG" => number(0).map(|x| rounded(x.log10(&ctx))),
        "YEAR" | "MONTH" | "DAY" => date().map(|d| {
            let (y, m, dd) = cal15::cal::ymd(d);
            count(match name {
                "YEAR" => y,
                "MONTH" => m,
                _ => dd,
            })
        }),
        "HOUR" => secs().map(|s| count((s / 3600) as i64)),
        "MINUTE" => secs().map(|s| count((s / 60 % 60) as i64)),
        "SECOND" => secs().map(|s| count((s % 60) as i64)),
        "DAYOFWEEK" => date().map(|d| count(cal15::cal::day_of_week(d))),
        "DAYNAME" => date().map(|d| {
            let i = usize::try_from(cal15::cal::day_of_week(d) - 1).unwrap_or(0);
            V::Text(names.day_names[i % 7].clone())
        }),
        "MONTHNAME" => date().map(|d| {
            let i = usize::try_from(cal15::cal::ymd(d).1 - 1).unwrap_or(0);
            V::Text(names.month_names[i % 12].clone())
        }),
        "STRVAL" => Some(V::Text(text)),
        "NUMVAL" => num(0).map(V::Num),
        "DATEVAL" => match a[0] {
            V::Date(d) => Some(V::Date(d)),
            _ => temporal("DATE", &text),
        },
        _ => None,
    };
    r.unwrap_or(V::Null)
}

/// Runs `query` and joins its rows: `fsep` between values, `rsep`
/// between rows (`,` and `¶` when empty).
pub fn execute(
    query: &str,
    fsep: &str,
    rsep: &str,
    args: &[Value],
    ctx: &dyn Context,
    loc: &'static LocaleElements,
) -> Result<String, SqlError> {
    let q: Vec<char> = query.chars().collect();
    let toks = lex(&q);
    if let Some(Token {
        tok: Tok::Id(w, false),
        ..
    }) = toks.first()
        && ["INSERT", "UPDATE", "DELETE"]
            .iter()
            .any(|k| k.eq_ignore_ascii_case(w))
    {
        return Err(SqlError {
            fql: "",
            code: 3,
            line: 1,
            column: 0,
            message: "Unavailable command".into(),
        });
    }
    let mut parser = Parser {
        toks,
        i: 0,
        params: 0,
        depth: 0,
        links: 0,
    };
    let mut query = parser
        .query()
        .and_then(|q| {
            if *parser.peek() == Tok::End {
                Ok(q)
            } else {
                Err(parser.fail())
            }
        })
        .map_err(|(p, _)| syntax(p))?;
    Resolver { ctx, loc }.query(&mut query, &mut Vec::new())?;
    let params: Vec<V> = args.iter().map(|v| V::from_value(v, "", loc)).collect();
    let now = match ctx.get("CurrentTimestamp") {
        Value::Temporal(cal15::Value::Timestamp(us, _)) => us,
        _ => 0,
    };
    let names = match ctx.get("ApplicationLanguage").to_text(loc).as_str() {
        "English" => fmlocale::en_us(),
        _ => fmlocale::fr_fr(),
    };
    let rows = Run {
        params: &params,
        now,
        names,
    }
    .query(&query, &[]);
    let fsep = if fsep.is_empty() { "," } else { fsep };
    let rsep = if rsep.is_empty() { "\r" } else { rsep };
    Ok(rows
        .iter()
        .map(|r| r.iter().map(V::out).collect::<Vec<_>>().join(fsep))
        .collect::<Vec<_>>()
        .join(rsep))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// SCR-13 v1.5, CAL-17 v1.4 LK14: a number field's `?` and a
    /// calculation's.
    #[test]
    fn an_error_reads_as_its_column_has_it() {
        let read = |ty| V::from_value(&Value::Text("?".into()), ty, fmlocale::en_us());
        assert_eq!(
            (read("Number").out(), read(NUMBER_RESULT).out()),
            ("?".into(), String::new())
        );
        assert!(!read("Number").is_null() && !read(NUMBER_RESULT).is_null());
    }
}
