//! `06` ↔ cal01's [`Expr`], and an `Expr` as `05` tokens.

use crate::codes::{self, Arity};
use crate::token::{FieldRef, Num, Str, Tok};
use crate::tree::Node;
use crate::{Error, Names};
use cal01::{BinOp, Expr, Target, UnOp, Value};
use cal02::{Decimal, Number};

fn pi() -> Number {
    Number::pi(&cal02::Context::default())
}

fn one() -> Num {
    Num {
        int: vec![1],
        frac: [0, 0],
        exponent: false,
    }
}

/// A number constant as cal01 holds a literal (exact, D = max(16, decimals)).
pub fn num_value(n: &Num) -> Result<Number, Error> {
    let digits = format!("{}{:09}{:09}", n.int_digits(), n.frac[0], n.frac[1]);
    Number::exact(Decimal::from_digits(false, &digits, -18))
        .map_err(|_| Error::Unsupported("number"))
}

/// A non-negative number as a constant; `None` past 18 decimals.
pub fn number_num(n: &Number) -> Option<Num> {
    let v = n.value();
    if v.is_negative() {
        return None;
    }
    let (d, e) = v.digits();
    let (int, frac) = if e >= 0 {
        (format!("{d}{}", "0".repeat(e as usize)), String::new())
    } else {
        let e = (-e) as usize;
        let d = format!("{d:0>e$}");
        let (i, f) = d.split_at(d.len() - e);
        (i.to_string(), f.to_string())
    };
    Num::from_digits(&int, &frac, false)
}

fn field_ref(names: &dyn Names, table: Option<&str>, name: &str) -> Result<FieldRef, Error> {
    names.field_id(table, name).ok_or_else(|| {
        Error::Unresolved(match table {
            Some(t) => format!("{t}::{name}"),
            None => name.to_string(),
        })
    })
}

fn code_of(f: &str) -> Result<u8, Error> {
    codes::function_code(f)
        .map(|c| c.0)
        .ok_or(Error::Unsupported("function code not in CAL-42a (CAL-42b)"))
}

/// The `06` tokens of a cal01 expression, fields through `names`.
///
/// 🔸 Let slots: a name's slot is its position among the Let names in
/// scope (outer first), a name entering scope after its value.
pub fn exec_tokens(e: &Expr, names: &dyn Names) -> Result<Vec<Tok>, Error> {
    let mut out = Vec::new();
    exec(e, names, &mut Vec::new(), &mut out)?;
    Ok(out)
}

fn exec(
    e: &Expr,
    names: &dyn Names,
    scope: &mut Vec<String>,
    out: &mut Vec<Tok>,
) -> Result<(), Error> {
    let go = |e: &Expr, scope: &mut Vec<String>, out: &mut Vec<Tok>| exec(e, names, scope, out);
    match e {
        Expr::Lit(Value::Text(s)) => out.push(Tok::Text(Str::new(s))),
        Expr::Lit(Value::Number(Some(n))) if *n == pi() => out.push(Tok::Const(codes::PI)),
        Expr::Lit(Value::Number(Some(n))) => {
            // 🔸 06 has no negative constant (§4): unary minus.
            if n.value().is_negative() {
                out.push(Tok::Op(codes::NEG));
            }
            let num = number_num(&n.abs()).ok_or(Error::Unsupported("over 18 decimals"))?;
            out.push(Tok::Num(num));
        }
        Expr::Lit(_) => return Err(Error::Unsupported("literal")),
        Expr::Field { table, name } => out.push(Tok::Field {
            whole: false,
            r: field_ref(names, table.as_deref(), name)?,
            rep: 1,
        }),
        Expr::LetRef(n) => {
            let slot = scope
                .iter()
                .rposition(|s| s == n)
                .ok_or(Error::Unresolved(n.clone()))?;
            out.push(Tok::Slot(
                u8::try_from(slot).map_err(|_| Error::Unsupported("256 Let names"))?,
            ));
        }
        Expr::Var { name, rep: None } => out.push(Tok::Var(Str::new(name))),
        Expr::Var { .. } => return Err(Error::Unsupported("variable repetition")),
        Expr::Unary(op, a) => {
            out.push(Tok::Op(match op {
                UnOp::Neg => codes::NEG,
                UnOp::Not => codes::NOT,
                UnOp::Pos => return Err(Error::Unsupported("unary +")),
            }));
            go(a, scope, out)?;
        }
        Expr::Binary(op, a, b) => {
            out.push(Tok::Op(codes::binop_code(*op)));
            go(a, scope, out)?;
            go(b, scope, out)?;
        }
        Expr::Get(p) => out.push(Tok::Get(
            codes::get_code(p).ok_or(Error::Unsupported("Get parameter not in CAL-42a"))?,
        )),
        Expr::Let(defs, body) => {
            out.push(counted(codes::LET, defs.len())?);
            let mark = scope.len();
            for (t, v) in defs {
                let Target::Local(n) = t else {
                    return Err(Error::Unsupported("Let on a variable"));
                };
                go(v, scope, out)?;
                scope.push(n.clone());
            }
            go(body, scope, out)?;
            scope.truncate(mark);
        }
        Expr::While { .. } => return Err(Error::Unsupported("While")),
        Expr::Call(f, args) => {
            let code = code_of(f)?;
            match code {
                codes::CASE => {
                    let pairs = args.len() / 2;
                    let default = args.len() % 2 == 1;
                    out.push(counted(code, pairs + usize::from(default))?);
                    for a in &args[..2 * pairs] {
                        go(a, scope, out)?;
                    }
                    if let Some(d) = args.get(2 * pairs) {
                        out.push(Tok::Num(one()));
                        go(d, scope, out)?;
                    }
                }
                codes::LIST => {
                    out.push(counted(code, args.len())?);
                    for a in args.iter().rev() {
                        go(a, scope, out)?;
                    }
                }
                _ => {
                    let Some((_, Arity::Fixed(n))) = codes::function(code) else {
                        return Err(Error::Unsupported("function"));
                    };
                    if args.len() != n {
                        return Err(Error::Unsupported("parameter count"));
                    }
                    out.push(Tok::Function { code, count: None });
                    match code {
                        codes::SET_PRECISION => {
                            go(&args[1], scope, out)?;
                            go(&args[0], scope, out)?;
                        }
                        codes::GET_REPETITION => {
                            let mut first = Vec::new();
                            go(&args[0], scope, &mut first)?;
                            if let [Tok::Field { whole, .. }] = first.as_mut_slice() {
                                *whole = true;
                            }
                            out.extend(first);
                            go(&args[1], scope, out)?;
                        }
                        _ => {
                            for a in args {
                                go(a, scope, out)?;
                            }
                        }
                    }
                }
            }
        }
    }
    Ok(())
}

fn counted(code: u8, n: usize) -> Result<Tok, Error> {
    Ok(Tok::Function {
        code,
        count: Some(u16::try_from(n).map_err(|_| Error::Unsupported("count"))?),
    })
}

/// An evaluable cal01 expression from a parsed `06`. `let_names` names the
/// Let definitions in order of appearance ([`crate::let_names`] of `05`);
/// past its end they are `_1`, `_2` …
pub fn to_expr(node: &Node, names: &dyn Names, let_names: &[String]) -> Result<Expr, Error> {
    let mut b = Back {
        names,
        let_names,
        defs: 0,
        scope: Vec::new(),
    };
    b.expr(node)
}

struct Back<'a> {
    names: &'a dyn Names,
    let_names: &'a [String],
    defs: usize,
    scope: Vec<String>,
}

impl Back<'_> {
    fn field(&self, r: FieldRef) -> Result<Expr, Error> {
        let missing =
            || Error::Unresolved(format!("field {} of occurrence {}", r.field, r.occurrence));
        let name = self.names.field_name(r).ok_or_else(missing)?;
        let table = match r.occurrence == self.names.context() {
            true => None,
            false => Some(
                self.names
                    .occurrence_name(r.occurrence)
                    .ok_or_else(missing)?,
            ),
        };
        Ok(Expr::Field { table, name })
    }

    /// The operands in source order, so Let definitions are named in the
    /// order `05` holds them.
    fn args(&mut self, n: &Node, code: u8) -> Result<Vec<Expr>, Error> {
        let mut order: Vec<&Node> = n.args.iter().collect();
        if code == codes::LIST || code == codes::SET_PRECISION {
            order.reverse();
        }
        order.into_iter().map(|a| self.expr(a)).collect()
    }

    fn expr(&mut self, n: &Node) -> Result<Expr, Error> {
        let bx = Box::new;
        Ok(match &n.tok {
            Tok::Num(v) => Expr::Lit(Value::number(num_value(v)?)),
            Tok::Text(s) => Expr::Lit(Value::Text(s.as_str().into())),
            Tok::Field { r, .. } => self.field(*r)?,
            Tok::Var(s) => Expr::Var {
                name: s.as_str().into(),
                rep: None,
            },
            Tok::Slot(k) => Expr::LetRef(
                self.scope
                    .get(usize::from(*k))
                    .ok_or(Error::Malformed("Let slot out of scope"))?
                    .clone(),
            ),
            Tok::Const(codes::PILCROW) => Expr::Lit(Value::Text("\r".into())),
            Tok::Const(codes::TRUE) => Expr::Lit(Value::boolean(true)),
            Tok::Const(_) => Expr::Lit(Value::number(pi())),
            Tok::Get(c) => Expr::Get(
                codes::get_param(*c).ok_or(Error::Unsupported("Get parameter (CAL-42b)"))?,
            ),
            Tok::Op(c) if n.args.len() == 1 => {
                let op = if *c == codes::NOT {
                    UnOp::Not
                } else {
                    UnOp::Neg
                };
                Expr::Unary(op, bx(self.expr(&n.args[0])?))
            }
            Tok::Op(c) => {
                let op: BinOp = codes::binop(*c).ok_or(Error::Malformed("operator"))?;
                let [a, b] = n.args.as_slice() else {
                    return Err(Error::Malformed("operands"));
                };
                Expr::Binary(op, bx(self.expr(a)?), bx(self.expr(b)?))
            }
            Tok::Function {
                code: codes::LET,
                count: Some(c),
            } => {
                let mark = self.scope.len();
                let (values, body) = n.args.split_at(usize::from(*c));
                let mut defs = Vec::new();
                for v in values {
                    self.defs += 1;
                    let name = self
                        .let_names
                        .get(self.defs - 1)
                        .cloned()
                        .unwrap_or_else(|| format!("_{}", self.defs));
                    defs.push((Target::Local(name.clone()), self.expr(v)?));
                    self.scope.push(name);
                }
                let body = self.expr(body.first().ok_or(Error::Malformed("Let body"))?)?;
                self.scope.truncate(mark);
                Expr::Let(defs, bx(body))
            }
            Tok::Function { code, .. } => {
                let name = codes::function(*code)
                    .ok_or(Error::UnknownFunction(*code))?
                    .0;
                let mut args = self.args(n, *code)?;
                // 🔸 Case: the inserted constant 1 marks the default.
                let l = n.args.len();
                if *code == codes::CASE && l >= 4 && n.args[l - 2].tok == Tok::Num(one()) {
                    args.remove(l - 2);
                }
                Expr::Call(name, args)
            }
            _ => return Err(Error::Malformed("source-only token in 06")),
        })
    }
}

/// The `05` tokens of a cal01 expression, as FileMaker would hold it typed
/// without blanks: parentheses only where precedence needs them, a space
/// around `and`, `or`, `xor` and after `not`.
pub fn source_tokens(e: &Expr, names: &dyn Names) -> Result<Vec<Tok>, Error> {
    let mut out = Vec::new();
    src(e, names, &mut out)?;
    Ok(out)
}

fn level(e: &Expr) -> u8 {
    match e {
        Expr::Binary(op, ..) => match op {
            BinOp::Or | BinOp::Xor => 1,
            BinOp::And => 2,
            BinOp::Cmp(_) => 3,
            BinOp::Concat => 4,
            BinOp::Add | BinOp::Sub => 5,
            BinOp::Mul | BinOp::Div => 6,
            BinOp::Pow => 7,
        },
        _ => 8,
    }
}

fn space() -> Tok {
    Tok::Space(Str::new(" "))
}

fn src(e: &Expr, names: &dyn Names, out: &mut Vec<Tok>) -> Result<(), Error> {
    let wrap = |e: &Expr, paren: bool, out: &mut Vec<Tok>| -> Result<(), Error> {
        if paren {
            out.push(Tok::LParen);
        }
        src(e, names, out)?;
        if paren {
            out.push(Tok::RParen);
        }
        Ok(())
    };
    let call = |code: u8, args: &[&Expr], out: &mut Vec<Tok>| -> Result<(), Error> {
        out.extend([Tok::Function { code, count: None }, Tok::LParen]);
        for (i, a) in args.iter().enumerate() {
            if i > 0 {
                out.push(Tok::Semi);
            }
            src(a, names, out)?;
        }
        out.push(Tok::RParen);
        Ok(())
    };
    match e {
        Expr::Lit(Value::Number(Some(n))) if *n == pi() => out.push(Tok::Const(codes::PI)),
        Expr::Lit(Value::Number(Some(n))) => {
            if n.value().is_negative() {
                out.push(Tok::Op(0x26));
            }
            out.push(Tok::Num(
                number_num(&n.abs()).ok_or(Error::Unsupported("over 18 decimals"))?,
            ));
        }
        Expr::Unary(op, a) => {
            match op {
                UnOp::Neg => out.push(Tok::Op(0x26)),
                UnOp::Not => out.extend([Tok::Op(codes::NOT), space()]),
                UnOp::Pos => return Err(Error::Unsupported("unary +")),
            }
            wrap(a, matches!(**a, Expr::Binary(..)), out)?;
        }
        Expr::Binary(op, a, b) => {
            let l = level(e);
            wrap(a, level(a) < l, out)?;
            let code = codes::binop_code(*op);
            let word = matches!(op, BinOp::Or | BinOp::Xor | BinOp::And);
            if word {
                out.push(space());
            }
            out.push(Tok::Op(code));
            if word {
                out.push(space());
            }
            wrap(b, level(b) <= l, out)?;
        }
        Expr::LetRef(n) => out.push(Tok::Local(Str::new(n))),
        Expr::Get(p) => {
            let c = codes::get_code(p).ok_or(Error::Unsupported("Get parameter not in CAL-42a"))?;
            out.extend([
                Tok::Function {
                    code: codes::GET,
                    count: None,
                },
                Tok::LParen,
                Tok::GetParam(c),
                Tok::RParen,
            ]);
        }
        Expr::Let(defs, body) => {
            out.extend([
                Tok::Function {
                    code: codes::LET,
                    count: None,
                },
                Tok::LParen,
            ]);
            let list = defs.len() > 1;
            if list {
                out.push(Tok::LBracket);
            }
            for (i, (t, v)) in defs.iter().enumerate() {
                let Target::Local(n) = t else {
                    return Err(Error::Unsupported("Let on a variable"));
                };
                if i > 0 {
                    out.push(Tok::Semi);
                }
                out.extend([Tok::Local(Str::new(n)), Tok::Op(0x44)]);
                src(v, names, out)?;
            }
            if list {
                out.push(Tok::RBracket);
            }
            out.push(Tok::Semi);
            src(body, names, out)?;
            out.push(Tok::RParen);
        }
        Expr::Call(f, args) => call(code_of(f)?, &args.iter().collect::<Vec<_>>(), out)?,
        // Leaves are the same tokens as in 06.
        _ => out.extend(exec_tokens(e, names)?),
    }
    Ok(())
}
