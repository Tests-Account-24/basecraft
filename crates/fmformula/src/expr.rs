//! `06` ↔ cal01's [`Expr`], and an `Expr` as `05` tokens.
//!
//! Functions map to cal01 by name ([`codes::function_named`], case-
//! insensitive): an `Expr::Call` carries the CAL-42b canonical name, which
//! cal01 may or may not evaluate.

use crate::codes::{self, Code, Func, Shape};
use crate::token::{FieldRef, Num, QUALIFIED, Str, Tok};
use crate::tree::Node;
use crate::{Error, Names};
use cal01::{BinOp, Expr, Target, UnOp, Value};
use cal02::{Decimal, Number};

fn pi() -> Number {
    Number::pi(&cal02::Context::default())
}

fn one() -> Option<Num> {
    Num::from_digits("1", "", false)
}

/// A number constant as cal01 holds a literal (exact, D = max(16, decimals)).
pub fn num_value(n: &Num) -> Result<Number, Error> {
    let digits = format!("{}{}", n.int_digits(), n.all_frac_digits());
    let exp = -9 * n.frac.len() as i64;
    Number::exact(Decimal::from_digits(false, &digits, exp))
        .map_err(|_| Error::Unsupported("number"))
}

/// A non-negative number as a constant (scale: its decimals, at least 16).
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

fn func_of(f: &str) -> Result<&'static Func, Error> {
    codes::function_named(f).ok_or(Error::Unsupported("function not in CAL-42b"))
}

/// The `06` tokens of a cal01 expression, fields through `names`.
///
/// 🔸 Let slots: a name's slot is its position among the Let names in
/// scope (outer first), a name entering scope after its value, so nested
/// `Let`s continue the numbering (CAL-42b §2.1).
///
/// A custom function call is `1C` in final position and `1B` elsewhere
/// (SCH-07 §2.3 v1.3): final is the whole formula, the result of a final
/// `Let`, or a result of a final `If`, `Case` (default included) or
/// `Choose`. Arguments of other functions are not final.
pub fn exec_tokens(e: &Expr, names: &dyn Names) -> Result<Vec<Tok>, Error> {
    let mut out = Vec::new();
    let mut scope = lower(names.parameters());
    exec(e, names, &mut scope, &mut out, true)?;
    Ok(out)
}

fn exec(
    e: &Expr,
    names: &dyn Names,
    scope: &mut Vec<String>,
    out: &mut Vec<Tok>,
    tail: bool,
) -> Result<(), Error> {
    let go =
        |e: &Expr, scope: &mut Vec<String>, out: &mut Vec<Tok>| exec(e, names, scope, out, false);
    match e {
        Expr::Lit(Value::Text(s)) => out.push(Tok::Text(Str::new(s))),
        Expr::Lit(Value::Number(Some(n))) if *n == pi() => out.push(Tok::Const(codes::PI)),
        Expr::Lit(Value::Number(Some(n))) => {
            // 06 has no negative constant (CAL-42b §2.5): unary minus.
            if n.value().is_negative() {
                out.push(Tok::Op(codes::NEG));
            }
            out.push(Tok::Num(
                number_num(&n.abs()).ok_or(Error::Unsupported("number"))?,
            ));
        }
        Expr::Lit(_) => return Err(Error::Unsupported("literal")),
        Expr::Field { table, name } => out.push(Tok::Field {
            whole: false,
            flag: if table.is_some() { QUALIFIED } else { 0 },
            r: field_ref(names, table.as_deref(), name)?,
            rep: 1,
        }),
        Expr::LetRef(n) => {
            let slot = scope
                .iter()
                .rposition(|s| s == n)
                .ok_or(Error::Unresolved(n.clone()))?;
            out.push(Tok::Slot(
                u16::try_from(slot).map_err(|_| Error::Unsupported("65 536 Let names"))?,
            ));
        }
        Expr::Var { name, rep: None } => out.push(Tok::Var(Str::new(name))),
        // `E4` repetition variable (CAL-42a §2.3 v1.2).
        Expr::Var { name, rep: Some(r) } => {
            out.push(Tok::func(Code::Byte(codes::VAR_REP)));
            go(r, scope, out)?;
            out.push(Tok::Var(Str::new(name)));
        }
        Expr::Unary(op, a) => {
            out.push(match op {
                UnOp::Neg => Tok::Op(codes::NEG),
                UnOp::Not => Tok::Op(codes::NOT),
                // CAL-42a §2.4 v1.2: `GetAsNumber`.
                UnOp::Pos => Tok::func(Code::Byte(codes::GET_AS_NUMBER)),
            });
            go(a, scope, out)?;
        }
        Expr::Binary(op, a, b) => {
            out.push(Tok::Op(codes::binop_code(*op)));
            go(a, scope, out)?;
            go(b, scope, out)?;
        }
        Expr::Get(p) => out.push(Tok::Get(
            codes::get_code(p).ok_or(Error::Unsupported("Get parameter not in CAL-42b"))?,
        )),
        Expr::Let(defs, body) => {
            out.push(counted(Code::Byte(codes::LET), defs.len())?);
            let mark = scope.len();
            for (t, v) in defs {
                binding(t, v, names, scope, out, mark)?;
            }
            exec(body, names, scope, out, tail)?;
            scope.truncate(mark);
        }
        // CAL-42b §2.1 v1.2; slots as CAL-42a §2.7.
        Expr::While {
            init,
            cond,
            logic,
            result,
        } => {
            out.push(counted(Code::Byte(codes::WHILE), init.len())?);
            let mark = scope.len();
            for (t, v) in init {
                binding(t, v, names, scope, out, mark)?;
            }
            go(cond, scope, out)?;
            out.push(Tok::Count(
                u16::try_from(logic.len()).map_err(|_| Error::Unsupported("count"))?,
            ));
            for (t, v) in logic {
                binding(t, v, names, scope, out, mark)?;
            }
            go(result, scope, out)?;
            scope.truncate(mark);
        }
        Expr::Custom { name, args } => {
            out.push(Tok::Custom {
                flag: if tail { codes::CALL } else { codes::CALL_NEW },
                count: Some(u16::try_from(args.len()).map_err(|_| Error::Unsupported("count"))?),
                id: custom_id(names, name)?,
            });
            for a in args.iter().rev() {
                go(a, scope, out)?;
            }
        }
        Expr::Call(f, args) => {
            let func = func_of(f)?;
            let (code, n) = (func.code, args.len());
            if code == Code::Byte(codes::CASE) {
                let pairs = n / 2;
                let default = n % 2 == 1;
                out.push(counted(code, pairs + usize::from(default))?);
                for (i, a) in args[..2 * pairs].iter().enumerate() {
                    exec(a, names, scope, out, tail && i % 2 == 1)?;
                }
                if let Some(d) = args.get(2 * pairs) {
                    out.push(Tok::Num(one().ok_or(Error::Malformed("1"))?));
                    exec(d, names, scope, out, tail)?;
                }
                return Ok(());
            }
            if code == Code::Byte(codes::WHILE) {
                return Err(Error::Unsupported("While"));
            }
            match func.shape {
                Shape::A | Shape::C => {
                    let ok = match code {
                        Code::Byte(codes::IF) => n == 2 || n == 3,
                        _ => n == func.arity,
                    };
                    if !ok {
                        return Err(Error::Unsupported("parameter count"));
                    }
                    out.push(Tok::func(code));
                }
                _ => {
                    if n < func.arity {
                        return Err(Error::Unsupported("parameter count"));
                    }
                    let c = match code {
                        Code::Byte(codes::CHOOSE | codes::GET_FIELD) => n - 1,
                        _ => n,
                    };
                    out.push(counted(code, c)?);
                    if code == Code::Byte(codes::EVALUATE) {
                        out.push(Tok::Word(0)); // 🔸 the observed `0000`
                    }
                }
            }
            let mut order: Vec<usize> = (0..n).collect();
            if func.reversed {
                order.reverse();
            }
            for i in order {
                let mut arg = Vec::new();
                let branch = tail && matches!(code, Code::Byte(codes::IF | codes::CHOOSE)) && i > 0;
                exec(&args[i], names, scope, &mut arg, branch)?;
                // `Lookup`'s field is whole (CAL-42b §2.6 v1.2).
                let lookup =
                    matches!(code, Code::Byte(codes::LOOKUP | codes::LOOKUP_NEXT)) && i == 0;
                if (func.whole_arg(i) || lookup)
                    && let [Tok::Field { whole, .. }] = arg.as_mut_slice()
                {
                    *whole = true;
                }
                out.extend(arg);
            }
            if code == Code::Byte(codes::IF) && n == 2 {
                out.push(Tok::Missing);
            }
        }
    }
    Ok(())
}

/// A binding of a `Let` or `While` list starting at `list` in `scope`: a
/// new local name is its value and takes the next slot; a name the list
/// already binds is `E3` value 1 to its first slot, and a variable `E3`
/// value repetition variable, both using up a slot (CAL-42a §2.3, v1.3
/// §2.7).
fn binding(
    t: &Target,
    v: &Expr,
    names: &dyn Names,
    scope: &mut Vec<String>,
    out: &mut Vec<Tok>,
    list: usize,
) -> Result<(), Error> {
    match t {
        Target::Local(n) => match scope[list..].iter().position(|s| s == n) {
            Some(first) => {
                out.push(Tok::func(Code::Byte(codes::ASSIGN)));
                exec(v, names, scope, out, false)?;
                out.push(Tok::Num(one().ok_or(Error::Malformed("1"))?));
                out.push(Tok::Slot(
                    u16::try_from(list + first).map_err(|_| Error::Unsupported("slots"))?,
                ));
                scope.push(String::new());
            }
            None => {
                exec(v, names, scope, out, false)?;
                scope.push(n.clone());
            }
        },
        Target::Var(name, rep) => {
            out.push(Tok::func(Code::Byte(codes::ASSIGN)));
            exec(v, names, scope, out, false)?;
            repetition(rep.as_deref(), names, scope, out)?;
            out.push(Tok::Var(Str::new(name)));
            scope.push(String::new());
        }
    }
    Ok(())
}

/// The repetition of an assignment: 1 when none is written.
fn repetition(
    rep: Option<&Expr>,
    names: &dyn Names,
    scope: &mut Vec<String>,
    out: &mut Vec<Tok>,
) -> Result<(), Error> {
    match rep {
        Some(r) => exec(r, names, scope, out, false),
        None => {
            out.push(Tok::Num(one().ok_or(Error::Malformed("1"))?));
            Ok(())
        }
    }
}

fn lower(v: Vec<String>) -> Vec<String> {
    v.into_iter().map(|p| p.to_lowercase()).collect()
}

fn custom_id(names: &dyn Names, name: &str) -> Result<u32, Error> {
    Ok(names
        .custom_function_id(name)
        .ok_or_else(|| Error::Unresolved(name.to_string()))?
        .0)
}

fn counted(code: Code, n: usize) -> Result<Tok, Error> {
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
        scope: lower(names.parameters()),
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
    /// Qualified when written so (CAL-42b §2.3), or when the occurrence is
    /// not the context.
    fn field(&self, r: FieldRef, qualified: bool) -> Result<Expr, Error> {
        let missing =
            || Error::Unresolved(format!("field {} of occurrence {}", r.field, r.occurrence));
        let name = self.names.field_name(r).ok_or_else(missing)?;
        let table = match qualified || r.occurrence != self.names.context() {
            false => None,
            true => Some(
                self.names
                    .occurrence_name(r.occurrence)
                    .ok_or_else(missing)?,
            ),
        };
        Ok(Expr::Field { table, name })
    }

    /// A constant written as a word, as cal01 reads its name.
    fn constant(&self, name: &str) -> Result<Expr, Error> {
        cal01::parse_function(
            name,
            &[],
            fmlocale::en_us(),
            &crate::source::Resolve(self.names),
        )
        .map_err(Error::Syntax)
    }

    /// The next Let name of `05`, or `_k`.
    fn next_name(&mut self) -> String {
        self.defs += 1;
        self.let_names
            .get(self.defs - 1)
            .cloned()
            .unwrap_or_else(|| format!("_{}", self.defs))
    }

    /// A binding of a `Let` or `While` list; each takes a slot (CAL-42a
    /// §2.7): a plain value defines a name; `E3` value repetition target
    /// assigns a variable (no name) or a name already bound, by its slot
    /// (v1.3, V18).
    fn binding(&mut self, v: &Node) -> Result<(Target, Expr), Error> {
        if v.tok == Tok::func(Code::Byte(codes::ASSIGN))
            && let [value, rep, target] = v.args.as_slice()
        {
            match &target.tok {
                Tok::Var(s) => {
                    let rep = match Some(&rep.tok) == one().map(Tok::Num).as_ref() {
                        true => None,
                        false => Some(Box::new(self.expr(rep)?)),
                    };
                    let value = self.expr(value)?;
                    self.scope.push(String::new());
                    return Ok((Target::Var(s.as_str().into(), rep), value));
                }
                Tok::Slot(s) => {
                    // The name as `05` writes it again.
                    let name = self.next_name();
                    let value = self.expr(value)?;
                    let s = usize::from(*s);
                    let target = match self.scope.get(s) {
                        Some(t) if !t.is_empty() => t.clone(),
                        _ => name,
                    };
                    // 🔸 Our v1.2 writer gave a new loop name its own slot.
                    self.scope.push(match s == self.scope.len() {
                        true => target.clone(),
                        false => String::new(),
                    });
                    return Ok((Target::Local(target), value));
                }
                _ => {}
            }
        }
        let name = self.next_name();
        let value = self.expr(v)?;
        self.scope.push(name.clone());
        Ok((Target::Local(name), value))
    }

    /// The initial bindings, the condition, the loop count and bindings
    /// (`E3`), the result ([`codes::WHILE`]).
    fn while_(&mut self, n: &Node) -> Result<Expr, Error> {
        let a = &n.args;
        let Tok::Function { count: Some(k), .. } = n.tok else {
            return Err(Error::Malformed("While count"));
        };
        let k = usize::from(k);
        let m = match a.get(k + 1).map(|x| &x.tok) {
            Some(Tok::Count(m)) => usize::from(*m),
            _ => return Err(Error::Malformed("While count")),
        };
        if a.len() != k + m + 3 {
            return Err(Error::Malformed("While operands"));
        }
        let mark = self.scope.len();
        let mut init = Vec::new();
        for v in &a[..k] {
            init.push(self.binding(v)?);
        }
        let cond = Box::new(self.expr(&a[k])?);
        let mut logic = Vec::new();
        for v in &a[k + 2..k + 2 + m] {
            logic.push(self.binding(v)?);
        }
        let result = Box::new(self.expr(&a[k + 2 + m])?);
        self.scope.truncate(mark);
        Ok(Expr::While {
            init,
            cond,
            logic,
            result,
        })
    }

    fn expr(&mut self, n: &Node) -> Result<Expr, Error> {
        let bx = Box::new;
        Ok(match &n.tok {
            Tok::Num(v) => Expr::Lit(Value::number(num_value(v)?)),
            Tok::Text(s) => Expr::Lit(Value::Text(s.as_str().into())),
            Tok::Field { r, flag, .. } => self.field(*r, flag & QUALIFIED != 0)?,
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
            Tok::Const(codes::FALSE) => Expr::Lit(Value::boolean(false)),
            Tok::Const(codes::PI) => Expr::Lit(Value::number(pi())),
            // `LookupNext`'s direction, as cal01 reads the keyword.
            Tok::Const(c @ (codes::LOWER | codes::HIGHER)) => Expr::Lit(Value::Text(
                if *c == codes::LOWER {
                    "lower"
                } else {
                    "higher"
                }
                .into(),
            )),
            // A style constant: cal01's value of its name.
            Tok::Const(c) => {
                self.constant(codes::constant(*c).ok_or(Error::Malformed("unknown constant"))?)?
            }
            // A JSON type constant (CAL-42b §4.3), likewise.
            Tok::Function {
                code: code @ Code::Fixed { .. },
                ..
            } if codes::function(*code).is_none() => {
                self.constant(codes::function_name(*code).ok_or(Error::UnknownFunction(*code))?)?
            }
            // `$x[n]`: `E4` n `$x`.
            Tok::Function {
                code: Code::Byte(codes::VAR_REP),
                ..
            } => match n.args.as_slice() {
                [
                    rep,
                    Node {
                        tok: Tok::Var(s), ..
                    },
                ] => Expr::Var {
                    name: s.as_str().into(),
                    rep: Some(bx(self.expr(rep)?)),
                },
                _ => return Err(Error::Malformed("variable repetition")),
            },
            Tok::Function {
                code: Code::Byte(codes::WHILE),
                ..
            } => self.while_(n)?,
            Tok::Get(c) => Expr::Get(
                codes::get_param(*c).ok_or(Error::Unsupported("Get parameter not in CAL-42b"))?,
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
                code: Code::Byte(codes::LET),
                count: Some(c),
            } => {
                let mark = self.scope.len();
                let (values, body) = n.args.split_at(usize::from(*c));
                let mut defs = Vec::new();
                for v in values {
                    defs.push(self.binding(v)?);
                }
                let body = self.expr(body.first().ok_or(Error::Malformed("Let body"))?)?;
                self.scope.truncate(mark);
                Expr::Let(defs, bx(body))
            }
            Tok::Function { code, .. } => {
                let f = codes::function(*code).ok_or(Error::UnknownFunction(*code))?;
                // Evaluate's word is no argument; If's absent else is `00`.
                let mut order: Vec<&Node> = n
                    .args
                    .iter()
                    .filter(|a| !matches!(a.tok, Tok::Word(_)))
                    .collect();
                if f.code == Code::Byte(codes::IF)
                    && order.last().is_some_and(|a| a.tok == Tok::Missing)
                {
                    order.pop();
                }
                if f.reversed {
                    order.reverse();
                }
                // The operands in source order, so Let definitions are
                // named in the order `05` holds them. A `[ ]` group's items
                // follow flat, as cal01 holds them (CAL-42b v1.3 §2.7).
                let mut args = Vec::new();
                for a in order {
                    match a.tok {
                        Tok::Function {
                            code: Code::Byte(codes::GROUP),
                            ..
                        } => {
                            for g in a.args.iter().rev() {
                                args.push(self.expr(g)?);
                            }
                        }
                        _ => args.push(self.expr(a)?),
                    }
                }
                // Case: a last pair whose test is the constant 1 is the
                // default (🔸 so an explicit last test 1 reads as one).
                let l = n.args.len();
                if f.code == Code::Byte(codes::CASE)
                    && l >= 4
                    && Some(&n.args[l - 2].tok) == one().map(Tok::Num).as_ref()
                {
                    args.remove(l - 2);
                }
                Expr::Call(f.name, args)
            }
            Tok::Custom { id, .. } => Expr::Custom {
                name: self
                    .names
                    .custom_function_name(*id)
                    .ok_or_else(|| Error::Unresolved(format!("custom function {id}")))?,
                // Stored last first (SCH-07 §2.3).
                args: n
                    .args
                    .iter()
                    .rev()
                    .map(|a| self.expr(a))
                    .collect::<Result<_, _>>()?,
            },
            Tok::Missing => return Err(Error::Unsupported("absent argument")),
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
    match e {
        Expr::Lit(Value::Number(Some(n))) if *n == pi() => out.push(Tok::Const(codes::PI)),
        Expr::Lit(Value::Number(Some(n))) => {
            if n.value().is_negative() {
                out.push(Tok::Op(0x26));
            }
            out.push(Tok::Num(
                number_num(&n.abs()).ok_or(Error::Unsupported("number"))?,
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
            let c = codes::get_code(p).ok_or(Error::Unsupported("Get parameter not in CAL-42b"))?;
            out.extend([
                Tok::func(Code::Byte(codes::GET)),
                Tok::LParen,
                Tok::GetParam(c),
                Tok::RParen,
            ]);
        }
        Expr::Let(defs, body) => {
            out.extend([Tok::func(Code::Byte(codes::LET)), Tok::LParen]);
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
        Expr::Custom { name, args } => {
            out.push(Tok::Custom {
                flag: codes::CALL_NEW,
                count: None,
                id: custom_id(names, name)?,
            });
            if !args.is_empty() {
                out.push(Tok::LParen);
                for (i, a) in args.iter().enumerate() {
                    if i > 0 {
                        out.push(Tok::Semi);
                    }
                    src(a, names, out)?;
                }
                out.push(Tok::RParen);
            }
        }
        Expr::Call(f, args) => {
            let func = func_of(f)?;
            out.push(Tok::func(func.code));
            // A function without parameters is written without parentheses
            // (`Random`, `Self`, CAL-42b §4.1).
            if !(args.is_empty() && func.arity == 0) {
                out.push(Tok::LParen);
                for (i, a) in args.iter().enumerate() {
                    if i > 0 {
                        out.push(Tok::Semi);
                    }
                    src(a, names, out)?;
                }
                out.push(Tok::RParen);
            }
        }
        // Leaves are the same tokens as in 06.
        _ => out.extend(exec_tokens(e, names)?),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_constant_is_not_pi() {
        let names = crate::NameTable::default();
        let expr = |c| to_expr(&Node::leaf(Tok::Const(c)), &names, &[]);
        assert_eq!(expr(codes::PI), Ok(Expr::Lit(Value::number(pi()))));
        assert_eq!(expr(codes::FALSE), Ok(Expr::Lit(Value::boolean(false))));
        assert_eq!(expr(0xC9), Err(Error::Malformed("unknown constant")));
    }
}
