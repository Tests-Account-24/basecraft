//! CAL-41a v1.0: `ExecuteSQL` / `ExecuteSQLe`, a small single-table SQL
//! engine over [`crate::Context::sql_table`].
//!
//! Supported: `SELECT [DISTINCT|ALL] items FROM table [[AS] alias]
//! [WHERE c] [GROUP BY e, …] [HAVING c] [ORDER BY e [ASC|DESC], …]
//! [OFFSET n ROW[S]] [FETCH FIRST|NEXT n ROW[S] ONLY]`; `*`; `IN`,
//! `BETWEEN`, `LIKE`, `IS [NOT] NULL`, `AND` / `OR` / `NOT`, `+ - * / ||`,
//! `COUNT` / `SUM` / `AVG` / `MIN` / `MAX` (with `DISTINCT`), `?`
//! arguments, `DATE` / `TIME` / `TIMESTAMP '…'` literals. Names ignore
//! case, double quotes allowed.
//!
//! Choices (🔸 or out of scope):
//! - `_` in `LIKE` is one character; `ESCAPE` is a syntax error.
//! - Joins, subqueries, SQL functions, system tables and every statement
//!   other than `SELECT` (CAL-41b) are the syntax error FQL0001 (8310) at
//!   the first token not accepted.
//! - An unknown column is FQL0007 (8309) at the name.
//! - Sorting: NULL < numbers < dates / timestamps < times < text; text by
//!   code point, leading spaces ignored, trailing ones kept. So the text
//!   of a number field sorts after its numbers (first in `DESC`).
//! - Times read `HH:MM:SS`; a container is its text. A missing `?`
//!   argument is NULL.
//! - `MIN` / `MAX` over a column holding numbers ignore its text values;
//!   `SUM` / `AVG` read numbers and text that is a number.

use std::cmp::Ordering;

use cal02::{Decimal, Number};

use crate::{Context, LocaleElements, Value};

/// What `ExecuteSQL` reads of a table occurrence: every record of its
/// table (not the found set), in creation order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SqlTable {
    /// (field name, data type: `Text`, `Number`, `Date`, `Time`,
    /// `Timestamp` or `Container`), in creation order.
    pub columns: Vec<(String, String)>,
    /// One value per column for each record; empty text is NULL.
    pub rows: Vec<Vec<Value>>,
}

/// A refused query (§2.7).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SqlError {
    /// `FQL0001`, …
    pub fql: &'static str,
    /// What `EvaluationError` gives: 8310 syntax, 8309 unknown name.
    pub code: u32,
    pub line: usize,
    pub column: usize,
    pub message: String,
}

impl SqlError {
    /// `ExecuteSQLe`'s result.
    pub fn text(&self) -> String {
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
    Text(String),
    /// Day serial (cal15).
    Date(i64),
    Time(i128),
    /// Microseconds since 0001-01-01 (cal15).
    Ts(i128),
    Bool(bool),
}

impl V {
    fn from_value(v: &Value, loc: &'static LocaleElements) -> V {
        match v {
            Value::Number(None) => V::Null,
            Value::Number(Some(n)) => V::Num(n.visible()),
            Value::Temporal(cal15::Value::Date { serial, .. }) => V::Date(*serial),
            Value::Temporal(cal15::Value::Time { micros, .. }) => V::Time(*micros),
            Value::Temporal(cal15::Value::Timestamp(us, _)) => V::Ts(*us),
            v => match v.to_text(loc) {
                t if t.is_empty() => V::Null,
                t => V::Text(t),
            },
        }
    }

    /// The output form (§2.3), locale-free.
    fn out(&self) -> String {
        let hms = |us: i128| {
            let s = us.div_euclid(1_000_000);
            format!("{:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
        };
        let ymd = |serial: i64| {
            let (y, m, d) = cal15::cal::ymd(serial);
            format!("{y:04}-{m:02}-{d:02}")
        };
        match self {
            V::Null => String::new(),
            V::Num(x) => cal02::decimal_to_text(x, '.'),
            V::Text(t) => t.clone(),
            V::Date(s) => ymd(*s),
            V::Time(us) => hms(*us),
            V::Ts(us) => {
                let day = us.div_euclid(DAY_MICROS);
                format!("{} {}", ymd(day as i64 + 1), hms(us.rem_euclid(DAY_MICROS)))
            }
            V::Bool(b) => u8::from(*b).to_string(),
        }
    }

    fn num(&self) -> Option<Decimal> {
        match self {
            V::Num(x) => Some(x.clone()),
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
}

/// `[+-]digits[.digits][e[+-]digits]` (or `.digits`), nothing else.
fn parse_num(s: &str) -> Option<Decimal> {
    let (neg, s) = match s.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, s.strip_prefix('+').unwrap_or(s)),
    };
    let (mant, exp) = match s.find(['e', 'E']) {
        Some(i) => (&s[..i], s[i + 1..].parse::<i64>().ok()?),
        None => (s, 0),
    };
    let (int, frac) = mant.split_once('.').unwrap_or((mant, ""));
    let digits = format!("{int}{frac}");
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some(Decimal::from_digits(neg, &digits, exp - frac.len() as i64))
}

/// Equality and comparison (§2.4, §2.5): case-sensitive text, a text
/// argument converted for a number, a text never equal to a date.
fn compare(a: &V, b: &V) -> Option<Ordering> {
    match (a, b) {
        (V::Num(x), V::Num(y)) => Some(x.cmp(y)),
        (V::Num(x), V::Text(_)) => Some(x.cmp(&b.num()?)),
        (V::Text(_), V::Num(y)) => Some(a.num()?.cmp(y)),
        (V::Text(x), V::Text(y)) => Some(x.cmp(y)),
        (V::Time(x), V::Time(y)) => Some(x.cmp(y)),
        (V::Bool(x), V::Bool(y)) => Some(x.cmp(y)),
        _ => Some(a.instant()?.cmp(&b.instant()?)),
    }
}

/// `ORDER BY` order (§2.5): NULL and empty first, text by code point
/// without its leading spaces.
fn sort_cmp(a: &V, b: &V) -> Ordering {
    let rank = |v: &V| match v {
        V::Null => 0,
        V::Text(t) if t.is_empty() => 0,
        V::Bool(_) | V::Num(_) => 1,
        V::Date(_) | V::Ts(_) => 2,
        V::Time(_) => 3,
        V::Text(_) => 4,
    };
    rank(a).cmp(&rank(b)).then_with(|| match (a, b) {
        (V::Text(x), V::Text(y)) => x.trim_start_matches(' ').cmp(y.trim_start_matches(' ')),
        _ => compare(a, b).unwrap_or(Ordering::Equal),
    })
}

/// `LIKE`, case-sensitive: `%` any sequence, `_` one character.
fn like(s: &[char], p: &[char]) -> bool {
    match p.split_first() {
        None => s.is_empty(),
        Some(('%', rest)) => (0..=s.len()).any(|i| like(&s[i..], rest)),
        Some((c, rest)) => s.first().is_some_and(|x| *c == '_' || x == c) && like(&s[1..], rest),
    }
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

fn lex(q: &[char]) -> Result<Vec<Token>, usize> {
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
                    None => return Err(start),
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
            Tok::Num(parse_num(&text).ok_or(start)?)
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
            let s = SYMBOLS
                .iter()
                .find(|s| rest.starts_with(**s))
                .ok_or(start)?;
            i += s.len();
            Tok::Sym(s)
        };
        out.push(Token { tok, pos: start });
    }
    out.push(Token {
        tok: Tok::End,
        pos: q.len(),
    });
    Ok(out)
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

#[derive(Clone, Debug, PartialEq)]
enum E {
    Lit(V),
    Param(usize),
    Col {
        qual: Option<String>,
        name: String,
        pos: usize,
    },
    Idx(usize),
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
}

impl E {
    fn children(&mut self) -> Vec<&mut E> {
        match self {
            E::Agg(_, _, Some(a)) | E::Neg(a) | E::Not(a) | E::IsNull(a, _) => vec![&mut **a],
            E::Bin(_, a, b) | E::Like(a, b, _) => vec![&mut **a, &mut **b],
            E::Between(a, b, c, _) => vec![&mut **a, &mut **b, &mut **c],
            E::In(a, l, _) => std::iter::once(&mut **a).chain(l.iter_mut()).collect(),
            _ => Vec::new(),
        }
    }
}

enum Item {
    All,
    Expr(E, Option<String>),
}

struct Query {
    distinct: bool,
    items: Vec<Item>,
    table: String,
    table_pos: usize,
    alias: Option<String>,
    filter: Option<E>,
    group: Vec<E>,
    having: Option<E>,
    order: Vec<(E, bool)>,
    offset: usize,
    fetch: Option<usize>,
}

/// Words that cannot be a column or an alias.
const RESERVED: &[&str] = &[
    "ALL", "AND", "AS", "ASC", "BETWEEN", "BY", "CROSS", "DESC", "DISTINCT", "ESCAPE", "FETCH",
    "FROM", "FULL", "GROUP", "HAVING", "IN", "INNER", "IS", "JOIN", "LEFT", "LIKE", "NOT", "NULL",
    "OFFSET", "ON", "OR", "ORDER", "OUTER", "RIGHT", "SELECT", "UNION", "WHERE",
];

struct Parser {
    toks: Vec<Token>,
    i: usize,
    params: usize,
}

type P<T> = Result<T, usize>;

impl Parser {
    fn peek(&self) -> &Tok {
        &self.toks[self.i].tok
    }
    fn pos(&self) -> usize {
        self.toks[self.i].pos
    }
    fn bump(&mut self) -> Tok {
        let t = self.toks[self.i].tok.clone();
        if t != Tok::End {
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
        if self.kw(k) { Ok(()) } else { Err(self.pos()) }
    }
    fn sym(&mut self, s: &str) -> bool {
        let yes = matches!(self.peek(), Tok::Sym(x) if *x == s);
        if yes {
            self.i += 1;
        }
        yes
    }
    fn expect_sym(&mut self, s: &str) -> P<()> {
        if self.sym(s) { Ok(()) } else { Err(self.pos()) }
    }
    /// A name that is not a reserved word.
    fn name(&mut self) -> P<String> {
        match self.peek().clone() {
            Tok::Id(s, q) if q || !RESERVED.iter().any(|r| r.eq_ignore_ascii_case(&s)) => {
                self.i += 1;
                Ok(s)
            }
            _ => Err(self.pos()),
        }
    }
    fn count(&mut self) -> P<usize> {
        let p = self.pos();
        match self.bump() {
            Tok::Num(d) => Number::exact(d)
                .ok()
                .filter(|n| n.value().is_integer())
                .and_then(|n| usize::try_from(n.to_i64()?).ok())
                .ok_or(p),
            _ => Err(p),
        }
    }

    fn query(&mut self) -> P<Query> {
        self.expect_kw("SELECT")?;
        let distinct = self.kw("DISTINCT");
        if !distinct {
            self.kw("ALL");
        }
        let mut items = Vec::new();
        loop {
            if self.sym("*") {
                items.push(Item::All);
            } else {
                let e = self.or()?;
                let alias = if self.kw("AS") {
                    Some(self.name()?)
                } else {
                    None
                };
                items.push(Item::Expr(e, alias));
            }
            if !self.sym(",") {
                break;
            }
        }
        self.expect_kw("FROM")?;
        let table_pos = self.pos();
        let table = self.name()?;
        let alias = if self.kw("AS") || matches!(self.peek(), Tok::Id(..)) && !self.reserved_next()
        {
            Some(self.name()?)
        } else {
            None
        };
        let filter = if self.kw("WHERE") {
            Some(self.or()?)
        } else {
            None
        };
        let mut group = Vec::new();
        if self.kw("GROUP") {
            self.expect_kw("BY")?;
            loop {
                group.push(self.concat()?);
                if !self.sym(",") {
                    break;
                }
            }
        }
        let having = if self.kw("HAVING") {
            Some(self.or()?)
        } else {
            None
        };
        let mut order = Vec::new();
        if self.kw("ORDER") {
            self.expect_kw("BY")?;
            loop {
                let e = self.concat()?;
                let desc = self.kw("DESC");
                if !desc {
                    self.kw("ASC");
                }
                order.push((e, desc));
                if !self.sym(",") {
                    break;
                }
            }
        }
        let mut offset = 0;
        if self.kw("OFFSET") {
            offset = self.count()?;
            if !self.kw("ROWS") {
                self.kw("ROW");
            }
        }
        let mut fetch = None;
        if self.kw("FETCH") {
            if !self.kw("FIRST") {
                self.expect_kw("NEXT")?;
            }
            fetch = Some(self.count()?);
            if !self.kw("ROWS") {
                self.expect_kw("ROW")?;
            }
            self.expect_kw("ONLY")?;
        }
        if *self.peek() != Tok::End {
            return Err(self.pos());
        }
        Ok(Query {
            distinct,
            items,
            table,
            table_pos,
            alias,
            filter,
            group,
            having,
            order,
            offset,
            fetch,
        })
    }

    fn reserved_next(&self) -> bool {
        matches!(self.peek(), Tok::Id(s, false) if RESERVED.iter().any(|r| r.eq_ignore_ascii_case(s)))
    }

    fn or(&mut self) -> P<E> {
        let mut a = self.and()?;
        while self.kw("OR") {
            a = E::Bin(Op::Or, Box::new(a), Box::new(self.and()?));
        }
        Ok(a)
    }
    fn and(&mut self) -> P<E> {
        let mut a = self.not()?;
        while self.kw("AND") {
            a = E::Bin(Op::And, Box::new(a), Box::new(self.not()?));
        }
        Ok(a)
    }
    fn not(&mut self) -> P<E> {
        if self.kw("NOT") {
            return Ok(E::Not(Box::new(self.not()?)));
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
            self.expect_sym("(")?;
            let mut list = vec![self.concat()?];
            while self.sym(",") {
                list.push(self.concat()?);
            }
            self.expect_sym(")")?;
            return Ok(E::In(b(a), list, neg));
        }
        if self.kw("LIKE") {
            return Ok(E::Like(b(a), b(self.concat()?), neg));
        }
        if neg { Err(self.pos()) } else { Ok(a) }
    }
    fn concat(&mut self) -> P<E> {
        let mut a = self.add()?;
        while self.sym("||") {
            a = E::Bin(Op::Cat, Box::new(a), Box::new(self.add()?));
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
            a = E::Bin(op, Box::new(a), Box::new(self.mul()?));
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
            a = E::Bin(op, Box::new(a), Box::new(self.unary()?));
        }
    }
    fn unary(&mut self) -> P<E> {
        if self.sym("-") {
            return Ok(E::Neg(Box::new(self.unary()?)));
        }
        if self.sym("+") {
            return self.unary();
        }
        self.primary()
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
                self.i += 1;
                let e = self.or()?;
                self.expect_sym(")")?;
                Ok(e)
            }
            Tok::Id(s, false) if s.eq_ignore_ascii_case("NULL") => {
                self.i += 1;
                Ok(E::Lit(V::Null))
            }
            Tok::Id(s, false)
                if ["DATE", "TIME", "TIMESTAMP"]
                    .iter()
                    .any(|k| k.eq_ignore_ascii_case(&s))
                    && matches!(self.toks[self.i + 1].tok, Tok::Str(_)) =>
            {
                self.i += 1;
                let Tok::Str(lit) = self.bump() else {
                    return Err(pos);
                };
                temporal(&s.to_ascii_uppercase(), &lit)
                    .map(E::Lit)
                    .ok_or(pos)
            }
            Tok::Id(s, false) if self.toks[self.i + 1].tok == Tok::Sym("(") => {
                let f = match s.to_ascii_uppercase().as_str() {
                    "COUNT" => Agg::Count,
                    "SUM" => Agg::Sum,
                    "AVG" => Agg::Avg,
                    "MIN" => Agg::Min,
                    "MAX" => Agg::Max,
                    // CAL-41b: other functions.
                    _ => return Err(pos),
                };
                self.i += 2;
                let distinct = self.kw("DISTINCT");
                let arg = if f == Agg::Count && !distinct && self.sym("*") {
                    None
                } else {
                    Some(Box::new(self.concat()?))
                };
                self.expect_sym(")")?;
                Ok(E::Agg(f, distinct, arg))
            }
            Tok::Id(..) => {
                let first = self.name()?;
                if self.sym(".") {
                    let pos = self.pos();
                    let name = self.name()?;
                    Ok(E::Col {
                        qual: Some(first),
                        name,
                        pos,
                    })
                } else {
                    Ok(E::Col {
                        qual: None,
                        name: first,
                        pos,
                    })
                }
            }
            _ => Err(pos),
        }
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
        let us = Number::exact(sec.mul(&Decimal::from_i64(1_000_000)))
            .ok()?
            .to_i64()?;
        Some((h * 3600 + m * 60) * 1_000_000 + i128::from(us))
    };
    Some(match kind {
        "DATE" => V::Date(date(s)?),
        "TIME" => V::Time(time(s)?),
        _ => {
            let (d, t) = s.split_once(' ').unwrap_or((s, "0:0:0"));
            V::Ts((i128::from(date(d)?) - 1) * DAY_MICROS + time(t)?)
        }
    })
}

// -------------------------------------------------------------- executor

/// (line, column) of the token at `pos` (§2.7): the column is the number
/// of characters before it on its line, at least 1. So `SELEC id …` is
/// (1:1) and `zz` in `SELECT id FROM zz` (character 16) is (1:15), as
/// observed.
fn pos_of(q: &[char], pos: usize) -> (usize, usize) {
    let (mut line, mut col) = (1, 0);
    for (i, c) in q[..pos.min(q.len())].iter().enumerate() {
        if *c == '\r' || (*c == '\n' && (i == 0 || q[i - 1] != '\r')) {
            line += 1;
            col = 0;
        } else if *c != '\n' {
            col += 1;
        }
    }
    (line, col.max(1))
}

fn error(q: &[char], pos: usize, fql: &'static str, code: u32, message: String) -> SqlError {
    let (line, column) = pos_of(q, pos);
    SqlError {
        fql,
        code,
        line,
        column,
        message,
    }
}

fn syntax(q: &[char], pos: usize) -> SqlError {
    error(
        q,
        pos,
        "FQL0001",
        8310,
        "There is an error in the syntax of the query.".into(),
    )
}

/// Replaces column names by indexes; whether `e` holds an aggregate.
fn resolve(
    e: &mut E,
    cols: &[(String, String)],
    quals: &[String],
) -> Result<bool, (usize, String)> {
    if let E::Col { qual, name, pos } = e {
        let found = qual
            .as_deref()
            .is_none_or(|q| quals.iter().any(|t| t.eq_ignore_ascii_case(q)))
            .then(|| cols.iter().position(|(c, _)| c.eq_ignore_ascii_case(name)))
            .flatten();
        *e = E::Idx(found.ok_or_else(|| (*pos, name.clone()))?);
        return Ok(false);
    }
    let mut agg = matches!(e, E::Agg(..));
    for c in e.children() {
        agg |= resolve(c, cols, quals)?;
    }
    Ok(agg)
}

struct Run<'a> {
    rows: &'a [Vec<V>],
    params: &'a [V],
}

impl Run<'_> {
    /// `e` over a set of rows: a column reads the first, an aggregate all.
    fn eval(&self, e: &E, set: &[usize]) -> V {
        let truth = |v: &V| match v {
            V::Null => None,
            V::Bool(b) => Some(*b),
            v => Some(v.num().is_some_and(|d| !d.is_zero())),
        };
        let bool_or_null = |b: Option<bool>| b.map_or(V::Null, V::Bool);
        match e {
            E::Lit(v) => v.clone(),
            E::Param(i) => self.params.get(*i).cloned().unwrap_or(V::Null),
            E::Col { .. } => V::Null,
            E::Idx(i) => set.first().map_or(V::Null, |&r| {
                self.rows[r].get(*i).cloned().unwrap_or(V::Null)
            }),
            E::Agg(f, distinct, arg) => self.aggregate(*f, *distinct, arg.as_deref(), set),
            E::Neg(a) => match self.eval(a, set).num() {
                Some(x) => V::Num(x.neg()),
                None => V::Null,
            },
            E::Not(a) => bool_or_null(truth(&self.eval(a, set)).map(|b| !b)),
            E::Bin(Op::And, a, b) => match (truth(&self.eval(a, set)), truth(&self.eval(b, set))) {
                (Some(false), _) | (_, Some(false)) => V::Bool(false),
                (Some(true), Some(true)) => V::Bool(true),
                _ => V::Null,
            },
            E::Bin(Op::Or, a, b) => match (truth(&self.eval(a, set)), truth(&self.eval(b, set))) {
                (Some(true), _) | (_, Some(true)) => V::Bool(true),
                (Some(false), Some(false)) => V::Bool(false),
                _ => V::Null,
            },
            E::Bin(Op::Cat, a, b) => V::Text(self.eval(a, set).out() + &self.eval(b, set).out()),
            E::Bin(op, a, b) => {
                let (a, b) = (self.eval(a, set), self.eval(b, set));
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
            E::IsNull(a, neg) => V::Bool(self.eval(a, set).is_null() != *neg),
            E::Between(a, lo, hi, neg) => {
                let v = self.eval(a, set);
                let ge = compare(&v, &self.eval(lo, set)).map(|o| o.is_ge());
                let le = compare(&v, &self.eval(hi, set)).map(|o| o.is_le());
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
                let v = self.eval(a, set);
                if v.is_null() {
                    return V::Null;
                }
                let found = list
                    .iter()
                    .any(|x| compare(&v, &self.eval(x, set)) == Some(Ordering::Equal));
                V::Bool(found != *neg)
            }
            E::Like(a, p, neg) => {
                let (v, p) = (self.eval(a, set), self.eval(p, set));
                if v.is_null() || p.is_null() {
                    return V::Null;
                }
                let s: Vec<char> = v.out().chars().collect();
                let p: Vec<char> = p.out().chars().collect();
                V::Bool(like(&s, &p) != *neg)
            }
        }
    }

    fn aggregate(&self, f: Agg, distinct: bool, arg: Option<&E>, set: &[usize]) -> V {
        let Some(arg) = arg else {
            return V::Num(Decimal::from_i64(set.len() as i64));
        };
        let mut vals: Vec<V> = set
            .iter()
            .map(|&r| self.eval(arg, &[r]))
            .filter(|v| !v.is_null())
            .collect();
        if distinct {
            let mut seen = Vec::new();
            vals.retain(|v| {
                let k = v.out();
                let new = !seen.contains(&k);
                seen.push(k);
                new
            });
        }
        let nums: Vec<Decimal> = vals.iter().filter_map(V::num).collect();
        let sum = || nums.iter().fold(Decimal::zero(), |a, b| a.add(b));
        match f {
            Agg::Count => V::Num(Decimal::from_i64(vals.len() as i64)),
            _ if matches!(f, Agg::Sum | Agg::Avg) && nums.is_empty() => V::Null,
            Agg::Sum => V::Num(sum()),
            Agg::Avg => divide(&sum(), &Decimal::from_i64(nums.len() as i64)),
            Agg::Min | Agg::Max => {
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

/// A quotient with 16 decimals (§2.3: `1/3`, `AVG`); NULL for 0.
fn divide(a: &Decimal, b: &Decimal) -> V {
    let q = Number::exact(a.clone())
        .and_then(|a| a.div(&Number::exact(b.clone())?, &cal02::Context::default()));
    q.map_or(V::Null, |n| V::Num(n.visible()))
}

fn arith(op: Op, a: &V, b: &V) -> V {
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
    let toks = lex(&q).map_err(|p| syntax(&q, p))?;
    let mut parser = Parser {
        toks,
        i: 0,
        params: 0,
    };
    let mut query = parser.query().map_err(|p| syntax(&q, p))?;
    let Some(table) = ctx.sql_table(&query.table) else {
        let message = format!("The table named \"{}\" does not exist.", query.table);
        return Err(error(&q, query.table_pos, "FQL0002", 8309, message));
    };
    let cols = &table.columns;
    let quals: Vec<String> = std::iter::once(query.table.clone())
        .chain(query.alias.clone())
        .collect();
    let unknown = |(pos, name): (usize, String)| {
        let message = format!(
            "The column named \"{name}\" does not exist in any table in the column reference's scope."
        );
        error(&q, pos, "FQL0007", 8309, message)
    };

    // `*`, then ORDER BY a position or an item's alias.
    let mut exprs: Vec<(E, Option<String>)> = Vec::new();
    for item in std::mem::take(&mut query.items) {
        match item {
            Item::All => exprs.extend((0..cols.len()).map(|i| (E::Idx(i), None))),
            Item::Expr(e, a) => exprs.push((e, a)),
        }
    }
    for (e, _) in &mut query.order {
        let by_pos = match e {
            E::Lit(V::Num(d)) => d
                .digits()
                .0
                .parse::<usize>()
                .ok()
                .filter(|_| d.is_integer()),
            _ => None,
        };
        if let Some(n) = by_pos {
            // 🔸 A position beyond the items: a syntax error at 1:1.
            let item = exprs.get(n.wrapping_sub(1)).ok_or_else(|| syntax(&q, 0))?;
            *e = item.0.clone();
        } else if let E::Col {
            qual: None, name, ..
        } = e
            && let Some((x, _)) = exprs
                .iter()
                .find(|(_, a)| a.as_deref().is_some_and(|a| a.eq_ignore_ascii_case(name)))
        {
            *e = x.clone();
        }
    }
    let mut grouped = !query.group.is_empty();
    for (e, _) in &mut exprs {
        grouped |= resolve(e, cols, &quals).map_err(unknown)?;
    }
    if let Some(e) = &mut query.filter {
        resolve(e, cols, &quals).map_err(unknown)?;
    }
    for e in &mut query.group {
        resolve(e, cols, &quals).map_err(unknown)?;
    }
    if let Some(e) = &mut query.having {
        grouped |= resolve(e, cols, &quals).map_err(unknown)?;
    }
    for (e, _) in &mut query.order {
        grouped |= resolve(e, cols, &quals).map_err(unknown)?;
    }

    let rows: Vec<Vec<V>> = table
        .rows
        .iter()
        .map(|r| r.iter().map(|v| V::from_value(v, loc)).collect())
        .collect();
    let params: Vec<V> = args.iter().map(|v| V::from_value(v, loc)).collect();
    let run = Run {
        rows: &rows,
        params: &params,
    };
    let holds =
        |e: &Option<E>, set: &[usize]| e.as_ref().is_none_or(|e| run.eval(e, set) == V::Bool(true));
    let kept: Vec<usize> = (0..rows.len())
        .filter(|&r| holds(&query.filter, &[r]))
        .collect();
    let mut sets: Vec<Vec<usize>> = if !grouped {
        kept.into_iter().map(|r| vec![r]).collect()
    } else if query.group.is_empty() {
        vec![kept]
    } else {
        // Groups by key, in key order (the empty group first).
        let key = |r: usize| -> Vec<V> { query.group.iter().map(|g| run.eval(g, &[r])).collect() };
        let same = |a: &[V], b: &[V]| {
            a.iter()
                .zip(b)
                .all(|(x, y)| x.is_null() == y.is_null() && x.out() == y.out())
        };
        let mut groups: Vec<(Vec<V>, Vec<usize>)> = Vec::new();
        for r in kept {
            let k = key(r);
            match groups.iter_mut().find(|(g, _)| same(g, &k)) {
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
    sets.retain(|s| holds(&query.having, s));

    let mut out: Vec<(Vec<String>, Vec<V>)> = sets
        .iter()
        .map(|s| {
            let vals = exprs.iter().map(|(e, _)| run.eval(e, s).out()).collect();
            let keys = query.order.iter().map(|(e, _)| run.eval(e, s)).collect();
            (vals, keys)
        })
        .collect();
    out.sort_by(|(_, a), (_, b)| {
        a.iter()
            .zip(b)
            .zip(&query.order)
            .map(|((x, y), (_, desc))| {
                let o = sort_cmp(x, y);
                if *desc { o.reverse() } else { o }
            })
            .find(|o| o.is_ne())
            .unwrap_or(Ordering::Equal)
    });
    let mut lines: Vec<Vec<String>> = Vec::new();
    for (vals, _) in out {
        if !(query.distinct && lines.contains(&vals)) {
            lines.push(vals);
        }
    }
    let fsep = if fsep.is_empty() { "," } else { fsep };
    let rsep = if rsep.is_empty() { "\r" } else { rsep };
    Ok(lines
        .into_iter()
        .skip(query.offset)
        .take(query.fetch.unwrap_or(usize::MAX))
        .map(|l| l.join(fsep))
        .collect::<Vec<_>>()
        .join(rsep))
}
