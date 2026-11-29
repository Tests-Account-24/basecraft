//! Minimal expression evaluator, enough to run the CAL-15 test vectors.
//!
//! Grammar (CAL-01 is out of scope; only what §2.2.2/§2.2.3 state is
//! implemented as a rule):
//! - literals: `"text"` (`¶` is a return), numbers with the locale decimal
//!   separator;
//! - `Name(arg; arg)` calls, bare identifiers are fields;
//! - unary `-`, `* /`, then `+ - &`, then `= ≠ < > ≤ ≥` (`<> <= >=` too),
//!   all left-associative, and parentheses.
//!
//! Locale rules (LOC-01 §2.6): literals use `Num.Decimal`; when it is not
//! `.`, a literal written with `.` (`1.9`) evaluates to error 102. When
//! `Text.Sep` is `,`, `,` also separates parameters, so a call with too
//! many parameters is error 1202; any other `,` left over is 1212.

use crate::{AsLocale, Ctx, LocaleElements, Num, Op, Value, arity, binary, call, negate};

/// Why an expression cannot be evaluated.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FormulaError {
    /// A syntax error with an error code the spec defines (1202, 1212).
    Code(u32),
    /// A syntax error the spec does not define.
    Unspecified(String),
}

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Num(Num),
    BadLiteral,
    Str(String),
    Ident(String),
    LParen,
    RParen,
    Semi,
    Comma,
    Minus,
    Op(Op),
}

fn lex(src: &str, loc: impl AsLocale) -> Result<Vec<Tok>, FormulaError> {
    let cs: Vec<char> = src.chars().collect();
    let mut i = 0;
    let mut out = Vec::new();
    let unspec = |m: String| Err(FormulaError::Unspecified(m));
    while i < cs.len() {
        let c = cs[i];
        let next = cs.get(i + 1).copied();
        i += 1;
        let tok = match c {
            ' ' | '\t' | '\r' | '\n' => continue,
            '"' => {
                let mut s = String::new();
                loop {
                    match cs.get(i) {
                        None => return unspec("unterminated string".into()),
                        Some('"') => break,
                        Some('¶') => s.push('\r'),
                        Some(&c) => s.push(c),
                    }
                    i += 1;
                }
                i += 1;
                Tok::Str(s)
            }
            '0'..='9' => {
                let start = i - 1;
                let digit = |j: usize| cs.get(j).is_some_and(char::is_ascii_digit);
                while digit(i) {
                    i += 1;
                }
                let mut bad = false;
                if cs.get(i) == Some(&loc.decimal_sep()) && digit(i + 1) {
                    i += 1;
                    while digit(i) {
                        i += 1;
                    }
                } else if loc.decimal_sep() != '.' && cs.get(i) == Some(&'.') && digit(i + 1) {
                    bad = true;
                    i += 1;
                    while digit(i) {
                        i += 1;
                    }
                }
                if bad {
                    Tok::BadLiteral
                } else {
                    let s: String = cs[start..i].iter().collect();
                    match Num::parse_exact(&s, loc.decimal_sep()) {
                        Some(n) => Tok::Num(n),
                        None => return unspec(format!("bad number {s}")),
                    }
                }
            }
            c if c.is_alphabetic() || c == '_' => {
                let start = i - 1;
                while cs.get(i).is_some_and(|c| c.is_alphanumeric() || *c == '_') {
                    i += 1;
                }
                Tok::Ident(cs[start..i].iter().collect())
            }
            '(' => Tok::LParen,
            ')' => Tok::RParen,
            ';' => Tok::Semi,
            ',' => Tok::Comma,
            '-' => Tok::Minus,
            '+' => Tok::Op(Op::Add),
            '*' => Tok::Op(Op::Mul),
            '/' => Tok::Op(Op::Div),
            '&' => Tok::Op(Op::Concat),
            '=' => Tok::Op(Op::Eq),
            '≠' => Tok::Op(Op::Ne),
            '≤' => Tok::Op(Op::Le),
            '≥' => Tok::Op(Op::Ge),
            '<' => match next {
                Some('>') => {
                    i += 1;
                    Tok::Op(Op::Ne)
                }
                Some('=') => {
                    i += 1;
                    Tok::Op(Op::Le)
                }
                _ => Tok::Op(Op::Lt),
            },
            '>' if next == Some('=') => {
                i += 1;
                Tok::Op(Op::Ge)
            }
            '>' => Tok::Op(Op::Gt),
            c => return unspec(format!("unexpected character {c:?}")),
        };
        out.push(tok);
    }
    Ok(out)
}

#[derive(Debug, Clone)]
enum Expr {
    Lit(Value),
    Field(String),
    Call(String, Vec<Expr>),
    Neg(Box<Expr>),
    Bin(Op, Box<Expr>, Box<Expr>),
}

struct Parser {
    toks: Vec<Tok>,
    pos: usize,
    loc: &'static LocaleElements,
}

impl Parser {
    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.pos)
    }
    fn bump(&mut self) -> Option<Tok> {
        let t = self.toks.get(self.pos).cloned();
        self.pos += 1;
        t
    }
    fn unexpected<T>(&self) -> Result<T, FormulaError> {
        Err(FormulaError::Unspecified(format!(
            "unexpected token {:?}",
            self.peek()
        )))
    }

    fn level(
        &mut self,
        ops: &[Op],
        sub: fn(&mut Parser) -> Result<Expr, FormulaError>,
    ) -> Result<Expr, FormulaError> {
        let mut lhs = sub(self)?;
        loop {
            let op = match self.peek() {
                Some(Tok::Op(o)) if ops.contains(o) => *o,
                Some(Tok::Minus) if ops.contains(&Op::Sub) => Op::Sub,
                _ => return Ok(lhs),
            };
            self.pos += 1;
            lhs = Expr::Bin(op, Box::new(lhs), Box::new(sub(self)?));
        }
    }
    fn expr(&mut self) -> Result<Expr, FormulaError> {
        self.level(
            &[Op::Eq, Op::Ne, Op::Lt, Op::Gt, Op::Le, Op::Ge],
            Parser::additive,
        )
    }
    fn additive(&mut self) -> Result<Expr, FormulaError> {
        self.level(&[Op::Add, Op::Sub, Op::Concat], Parser::multiplicative)
    }
    fn multiplicative(&mut self) -> Result<Expr, FormulaError> {
        self.level(&[Op::Mul, Op::Div], Parser::unary)
    }
    fn unary(&mut self) -> Result<Expr, FormulaError> {
        if self.peek() == Some(&Tok::Minus) {
            self.pos += 1;
            return Ok(Expr::Neg(Box::new(self.unary()?)));
        }
        self.primary()
    }
    fn primary(&mut self) -> Result<Expr, FormulaError> {
        match self.bump() {
            Some(Tok::Num(n)) => Ok(Expr::Lit(Value::Number(n))),
            Some(Tok::BadLiteral) => Ok(Expr::Lit(Value::Error(102))),
            Some(Tok::Str(s)) => Ok(Expr::Lit(Value::Text(s))),
            Some(Tok::LParen) => {
                let e = self.expr()?;
                match self.bump() {
                    Some(Tok::RParen) => Ok(e),
                    _ => self.unexpected(),
                }
            }
            Some(Tok::Ident(name)) if self.peek() == Some(&Tok::LParen) => {
                self.pos += 1;
                let mut args = vec![self.expr()?];
                loop {
                    match self.bump() {
                        Some(Tok::Semi) => {}
                        Some(Tok::Comma) if self.loc.elements().list_sep == ',' => {}
                        // LOC-01 F23: `Date(1,2,2019)` in fr-FR.
                        Some(Tok::Comma) => return Err(FormulaError::Code(1212)),
                        Some(Tok::RParen) => break,
                        _ => {
                            self.pos -= 1;
                            return self.unexpected();
                        }
                    }
                    args.push(self.expr()?);
                }
                match arity(&name) {
                    Some(n) if args.len() > n => Err(FormulaError::Code(1202)),
                    Some(n) if args.len() == n => Ok(Expr::Call(name, args)),
                    Some(_) => Err(FormulaError::Unspecified(format!(
                        "too few parameters for {name}"
                    ))),
                    None => Err(FormulaError::Unspecified(format!(
                        "unknown function {name}"
                    ))),
                }
            }
            Some(Tok::Ident(name)) => Ok(Expr::Field(name)),
            _ => {
                self.pos = self.pos.saturating_sub(1);
                self.unexpected()
            }
        }
    }
}

/// Parses an expression in the given locale.
fn parse(src: &str, loc: impl AsLocale) -> Result<Expr, FormulaError> {
    let mut p = Parser {
        toks: lex(src, loc)?,
        pos: 0,
        loc: loc.elements(),
    };
    let e = p.expr()?;
    match p.peek() {
        None => Ok(e),
        Some(Tok::Comma) => Err(FormulaError::Code(1212)),
        Some(_) => p.unexpected(),
    }
}

fn run(e: &Expr, ctx: &Ctx<impl AsLocale>, fields: &dyn Fn(&str) -> Option<Value>) -> Value {
    match e {
        Expr::Lit(v) => v.clone(),
        // Error 102 "Field is missing".
        Expr::Field(name) => fields(name).unwrap_or(Value::Error(102)),
        Expr::Neg(x) => negate(&run(x, ctx, fields), ctx.locale),
        Expr::Bin(op, a, b) => binary(*op, &run(a, ctx, fields), &run(b, ctx, fields), ctx.locale),
        Expr::Call(name, args) => {
            let args: Vec<Value> = args.iter().map(|a| run(a, ctx, fields)).collect();
            call(name, &args, ctx)
        }
    }
}

/// Evaluates `src`. A syntax error with a defined code becomes
/// `Value::Error(code)`, as `Evaluate` would report it; an undefined one
/// is returned as `Err`.
pub fn evaluate(
    src: &str,
    ctx: &Ctx<impl AsLocale>,
    fields: &dyn Fn(&str) -> Option<Value>,
) -> Result<Value, FormulaError> {
    match parse(src, ctx.locale) {
        Ok(e) => Ok(run(&e, ctx, fields)),
        Err(FormulaError::Code(c)) => Ok(Value::Error(c)),
        Err(e) => Err(e),
    }
}
