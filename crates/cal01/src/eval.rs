//! Core evaluator (CAL-01 §2.4): lazy `If`/`Case`/`Choose`/`and`/`or`,
//! `Let` scoping, recorded errors, `Evaluate` and `EvaluationError`.
//! Numbers, text and booleans delegate to cal02; dates and times to cal15.

use crate::lex::Cmp;
use crate::parse::{BinOp, Expr, Target, UnOp, parse};
use crate::{Context, Value};
use cal02::{ArithOp, CalcError, Context as Precision, Number, decimal_to_text};
use fmlocale::LocaleElements;
use std::cmp::Ordering;

pub(crate) type R = Result<Value, u32>;

pub(crate) fn c02_locale(loc: &LocaleElements) -> cal02::Locale {
    cal02::Locale {
        decimal: loc.decimal_sep,
        // Only cal02's date stand-ins use it; dates come from cal15 here.
        month_first: false,
    }
}

fn code(e: CalcError) -> u32 {
    e.code()
}

/// cal15 numbers → cal02 numbers, through their exact text.
fn n15_to_02(n: cal15::Num) -> Option<Number> {
    cal02::text_to_number(&n.render(fmlocale::en_us()), &cal02::Locale::EN_US)
        .ok()
        .flatten()
}

/// cal02 numbers → cal15 numbers (12 fixed decimals).
// ponytail: E-notation texts (|x| >= 1e9 round, < 1e-9) go through
// cal15's lenient text parse; exact conversion when cal15 needs big values.
fn n02_to_15(n: &Number) -> cal15::Num {
    let s = decimal_to_text(&n.visible(), '.');
    cal15::Num::parse_exact(&s, '.')
        .or_else(|| cal15::Num::from_text(&s, fmlocale::en_us()))
        .unwrap_or(cal15::Num::ZERO)
}

impl Value {
    pub(crate) fn to_c02(&self) -> cal02::Value {
        match self {
            Value::Text(t) => cal02::Value::Text(t.clone()),
            Value::Number(n) => cal02::Value::Number(n.clone()),
            Value::Temporal(v) => {
                let num = match v {
                    cal15::Value::Date { serial, .. } => cal15::Num::from_int(i128::from(*serial)),
                    cal15::Value::Time { micros, .. } | cal15::Value::Timestamp(micros, _) => {
                        cal15::Num::from_micros(*micros)
                    }
                    _ => cal15::Num::ZERO,
                };
                cal02::Value::Number(n15_to_02(num))
            }
        }
    }

    pub(crate) fn to_c15(&self) -> cal15::Value {
        match self {
            Value::Text(t) => cal15::Value::Text(t.clone()),
            Value::Number(None) => cal15::Value::empty(),
            Value::Number(Some(n)) => cal15::Value::Number(n02_to_15(n)),
            Value::Temporal(v) => v.clone(),
        }
    }

    fn from_c15(v: cal15::Value) -> R {
        Ok(match v {
            cal15::Value::Error(c) => return Err(if c == cal15::ERR_UNSPECIFIED { 0 } else { c }),
            cal15::Value::Text(t) => Value::Text(t),
            cal15::Value::Number(n) => Value::Number(n15_to_02(n)),
            v => Value::Temporal(v),
        })
    }

    fn from_c02(v: cal02::Value, loc: &cal02::Locale) -> Value {
        match v {
            cal02::Value::Number(n) => Value::Number(n),
            v => Value::Text(v.to_text(loc)),
        }
    }

    fn is_temporal(&self) -> bool {
        matches!(self, Value::Temporal(_))
    }
}

pub(crate) struct Eval<'c> {
    pub ctx: &'c mut dyn Context,
    pub loc: &'static LocaleElements,
    lets: Vec<(String, R)>,
    /// The error recorded by a Let definition (§2.4), shown by `EvaluationError`.
    pub recorded: Option<u32>,
}

impl<'c> Eval<'c> {
    pub fn new(ctx: &'c mut dyn Context, loc: &'static LocaleElements) -> Self {
        Eval {
            ctx,
            loc,
            lets: Vec::new(),
            recorded: None,
        }
    }

    fn l02(&self) -> cal02::Locale {
        c02_locale(self.loc)
    }

    fn number(&self, v: &Value) -> Result<Option<Number>, u32> {
        v.to_c02().to_number(&self.l02()).map_err(code)
    }

    fn truth(&self, v: &Value) -> Result<bool, u32> {
        v.to_c02().to_boolean(&self.l02()).map_err(code)
    }

    fn test(&mut self, e: &Expr) -> Result<bool, u32> {
        let v = self.eval(e)?;
        self.truth(&v)
    }

    /// Truncated integer, empty as 0.
    fn int(&self, v: &Value) -> Result<i64, u32> {
        Ok(self.number(v)?.map_or(0, |n| {
            decimal_to_text(&n.visible().trunc(0), '.')
                .parse()
                .unwrap_or(0)
        }))
    }

    pub fn eval(&mut self, e: &Expr) -> R {
        match e {
            Expr::Lit(v) => Ok(v.clone()),
            Expr::Field { table, name } => self.ctx.field(table.as_deref(), name),
            Expr::LetRef(n) => self
                .lets
                .iter()
                .rev()
                .find(|(k, _)| k == n)
                .map_or(Err(102), |(_, v)| v.clone()),
            Expr::Var { name, rep } => {
                let r = self.rep(rep)?;
                Ok(self.ctx.variable(name, r))
            }
            Expr::Get(p) => Ok(self.ctx.get(p)),
            Expr::Unary(op, x) => {
                let v = self.eval(x)?;
                match op {
                    // `-"a"` is 0 (§2.2): one operand, so as `0 - x`.
                    UnOp::Neg => self.arith(&Value::number(Number::zero()), BinOp::Sub, &v),
                    UnOp::Pos => self.arith(&Value::number(Number::zero()), BinOp::Add, &v),
                    UnOp::Not => Ok(Value::boolean(!self.truth(&v)?)),
                }
            }
            // Short-circuit (§2.4).
            Expr::Binary(BinOp::And, a, b) => {
                let r = self.test(a)? && self.test(b)?;
                Ok(Value::boolean(r))
            }
            Expr::Binary(BinOp::Or, a, b) => {
                let r = self.test(a)? || self.test(b)?;
                Ok(Value::boolean(r))
            }
            Expr::Binary(op, a, b) => {
                let a = self.eval(a)?;
                let b = self.eval(b)?;
                self.binary(*op, &a, &b)
            }
            Expr::Call(f, args) => self.call(f, args),
            Expr::Let(defs, body) => {
                let mark = self.lets.len();
                let r = self.let_(defs, body);
                self.lets.truncate(mark);
                r
            }
        }
    }

    fn rep(&mut self, rep: &Option<Box<Expr>>) -> Result<i64, u32> {
        match rep {
            None => Ok(1),
            Some(e) => {
                let v = self.eval(e)?;
                self.int(&v)
            }
        }
    }

    fn let_(&mut self, defs: &[(Target, Expr)], body: &Expr) -> R {
        for (target, e) in defs {
            // Evaluated even when unused; an error is recorded (§2.4).
            let v = self.eval(e);
            if let Err(c) = v {
                self.recorded.get_or_insert(c);
            }
            match target {
                Target::Local(n) => self.lets.push((n.clone(), v)),
                Target::Var(n, rep) => {
                    let r = self.rep(rep)?;
                    if let Ok(v) = v {
                        self.ctx.set_variable(n, r, v);
                    }
                }
            }
        }
        self.eval(body)
    }

    fn arith(&self, a: &Value, op: BinOp, b: &Value) -> R {
        if matches!(op, BinOp::Add | BinOp::Sub) && (a.is_temporal() || b.is_temporal()) {
            let op = if op == BinOp::Add {
                cal15::Op::Add
            } else {
                cal15::Op::Sub
            };
            return Value::from_c15(cal15::binary(op, &a.to_c15(), &b.to_c15(), self.loc));
        }
        let op = match op {
            BinOp::Add => ArithOp::Add,
            BinOp::Sub => ArithOp::Sub,
            BinOp::Mul => ArithOp::Mul,
            BinOp::Div => ArithOp::Div,
            _ => ArithOp::Pow,
        };
        let l = self.l02();
        cal02::arithmetic(&a.to_c02(), op, &b.to_c02(), &Precision::default(), &l)
            .map(|v| Value::from_c02(v, &l))
            .map_err(code)
    }

    fn binary(&self, op: BinOp, a: &Value, b: &Value) -> R {
        match op {
            BinOp::Concat => Ok(Value::Text(a.to_text(self.loc) + &b.to_text(self.loc))),
            BinOp::Xor => Ok(Value::boolean(self.truth(a)? != self.truth(b)?)),
            BinOp::Cmp(c) => {
                let ord = if a.is_temporal() || b.is_temporal() {
                    cal15::ordering(&a.to_c15(), &b.to_c15(), self.loc)
                } else {
                    cal02::compare(&a.to_c02(), &b.to_c02(), &self.l02()).map_err(code)?
                };
                Ok(Value::boolean(match c {
                    Cmp::Eq => ord == Ordering::Equal,
                    Cmp::Ne => ord != Ordering::Equal,
                    Cmp::Lt => ord == Ordering::Less,
                    Cmp::Gt => ord == Ordering::Greater,
                    Cmp::Le => ord != Ordering::Greater,
                    Cmp::Ge => ord != Ordering::Less,
                }))
            }
            _ => self.arith(a, op, b),
        }
    }

    fn call(&mut self, f: &str, args: &[Expr]) -> R {
        match f {
            // Only the chosen branch is evaluated (§2.4).
            "If" => {
                let t = self.eval(&args[0])?;
                if self.truth(&t)? {
                    self.eval(&args[1])
                } else {
                    args.get(2).map_or(Ok(Value::empty()), |e| self.eval(e))
                }
            }
            "Case" => {
                let mut i = 0;
                while i + 1 < args.len() {
                    let t = self.eval(&args[i])?;
                    if self.truth(&t)? {
                        return self.eval(&args[i + 1]);
                    }
                    i += 2;
                }
                args.get(i).map_or(Ok(Value::empty()), |e| self.eval(e))
            }
            "Choose" => {
                let v = self.eval(&args[0])?;
                let i = self.int(&v)?;
                match usize::try_from(i).ok().and_then(|i| args.get(i + 1)) {
                    Some(e) => self.eval(e),
                    None => Ok(Value::empty()),
                }
            }
            "Evaluate" => {
                let src = self.eval(&args[0])?.to_text(self.loc);
                for a in &args[1..] {
                    self.eval(a)?; // ponytail: trigger fields are a CAL-03 concern
                }
                let e = parse(&src, self.loc, &*self.ctx).map_err(|e| e.code)?;
                self.eval(&e)
            }
            "EvaluationError" => {
                let saved = self.recorded.take();
                let r = self.eval(&args[0]);
                let c = r.err().or(self.recorded).unwrap_or(0);
                self.recorded = saved;
                Ok(Value::number(Number::from_i64(i64::from(c))))
            }
            _ => {
                let vals = args
                    .iter()
                    .map(|a| self.eval(a))
                    .collect::<Result<Vec<_>, _>>()?;
                self.function(f, &vals)
            }
        }
    }

    /// Functions with eagerly evaluated parameters.
    fn function(&self, f: &str, v: &[Value]) -> R {
        let text = |i: usize| v[i].to_text(self.loc);
        Ok(match f {
            "Abs" => Value::Number(self.number(&v[0])?.map(|n| n.abs())),
            "Length" => Value::number(Number::from_i64(text(0).chars().count() as i64)),
            "Upper" => Value::Text(text(0).to_uppercase()),
            "GetAsText" => Value::Text(text(0)),
            "GetAsNumber" => Value::Number(self.number(&v[0])?),
            "Middle" => {
                let (start, n) = (self.int(&v[1])?, self.int(&v[2])?);
                let skip = usize::try_from(start - 1).unwrap_or(0);
                let take = usize::try_from(n).unwrap_or(0);
                Value::Text(text(0).chars().skip(skip).take(take).collect())
            }
            "Code" => {
                // Character codes from the last character, 5 digits each
                // after the first: `Code("a¶b")` = 980001300097.
                let cs: Vec<u32> = text(0).chars().map(u32::from).collect();
                let Some((last, rest)) = cs.split_last() else {
                    return Ok(Value::Number(None));
                };
                let mut s = last.to_string();
                for c in rest.iter().rev() {
                    s += &format!("{c:05}");
                }
                Value::Number(
                    cal02::text_to_number(&s, &cal02::Locale::EN_US)
                        .ok()
                        .flatten(),
                )
            }
            _ => {
                let args: Vec<cal15::Value> = v.iter().map(Value::to_c15).collect();
                let ctx = cal15::Ctx {
                    locale: self.loc,
                    current_year: self.ctx.current_year(),
                };
                return Value::from_c15(cal15::call(f, &args, &ctx));
            }
        })
    }

    /// §2.6: the Data Viewer's text for an expression. `Err` carries a
    /// marker that replaces the whole result.
    pub fn render(&mut self, e: &Expr) -> Result<String, &'static str> {
        match self.eval(e) {
            Ok(v) => Ok(v.to_text(self.loc)),
            Err(102) => Err(crate::FIELD_MISSING),
            Err(106) => Err(crate::TABLE_MISSING),
            Err(_) => match e {
                Expr::Binary(BinOp::Concat, a, b) => Ok(self.render(a)? + &self.render(b)?),
                _ => Ok("?".into()),
            },
        }
    }
}
