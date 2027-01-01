//! The executable form `06` of a source form `05` (CAL-42a §2.1: the same
//! expression in prefix order, without whitespace, comments or
//! parentheses). Working on the `05` tokens keeps what a parsed expression
//! loses: `¶` as `24`, the constants of CAL-42b §4.3, a text's stored bytes.

use crate::Error;
use crate::codes::{self, Code, Shape};
use crate::token::{Num, Str, Tok};
use crate::tree::Node;

/// The `06` tokens of the `05` tokens `src`. `params` are a custom
/// function's parameters (SCH-07 §2.2), slots 0 … first.
///
/// A formula that is only comments is `06` = `00` (CAL-42a §2.4 v1.2).
pub fn exec_of_source(src: &[Tok], params: &[String]) -> Result<Vec<Tok>, Error> {
    let toks: Vec<&Tok> = src.iter().filter(|t| !t.is_trivia()).collect();
    if toks.is_empty() {
        return Ok(vec![Tok::Missing]);
    }
    let mut p = P {
        t: toks,
        i: 0,
        scope: params
            .iter()
            .enumerate()
            .map(|(i, n)| (n.to_lowercase(), i as u16))
            .collect(),
        next: params.len() as u16,
        list: 0,
        depth: 0,
        height: 0,
    };
    let mut node = p.expr(0)?;
    if p.i != p.t.len() {
        return Err(Error::Malformed("tokens after the expression"));
    }
    tail(&mut node);
    Ok(node.tokens())
}

struct P<'a> {
    t: Vec<&'a Tok>,
    i: usize,
    /// Local names in scope and their slots (CAL-42a §2.7).
    scope: Vec<(String, u16)>,
    /// The next free slot number.
    next: u16,
    /// Where the binding list being read starts in `scope`.
    list: usize,
    /// Expressions open around the one being read.
    depth: usize,
    /// The height of the tree of the last expression read.
    height: usize,
}

/// Source nested deeper than this, or whose tree is higher, is refused, as
/// cal01 does: a hostile file would exhaust the stack.
const MAX_NESTING: usize = 200;
const MAX_HEIGHT: usize = 2000;
const TOO_DEEP: Error = Error::Malformed("nested too deeply");

fn one() -> Result<Node, Error> {
    Ok(Node::leaf(Tok::Num(
        Num::from_digits("1", "", false).ok_or(Error::Malformed("1"))?,
    )))
}

/// Binary operators by precedence, as cal01 groups them (all left-associative).
fn level(c: u8) -> Option<u8> {
    Some(match c {
        0x20 | 0x21 => 1,
        0x1F => 2,
        0x41..=0x49 => 3,
        0x50 => 4,
        0x25 | 0x26 => 5,
        0x27 | 0x28 => 6,
        0x29 => 7,
        _ => return None,
    })
}

fn counted(code: Code, n: usize) -> Result<Tok, Error> {
    Ok(Tok::Function {
        code,
        count: Some(u16::try_from(n).map_err(|_| Error::Unsupported("count"))?),
    })
}

/// One argument of a call: an expression, or a `[ … ]` group.
enum Arg {
    One(Node),
    Group(Vec<Node>),
}

impl P<'_> {
    fn peek(&self) -> Option<&Tok> {
        self.t.get(self.i).copied()
    }
    fn bump(&mut self) -> Result<&Tok, Error> {
        let t = self.t.get(self.i).copied().ok_or(Error::Truncated)?;
        self.i += 1;
        Ok(t)
    }
    fn eat(&mut self, t: &Tok) -> bool {
        let ok = self.peek() == Some(t);
        if ok {
            self.i += 1;
        }
        ok
    }
    fn expect(&mut self, t: &Tok, what: &'static str) -> Result<(), Error> {
        match self.eat(t) {
            true => Ok(()),
            false => Err(Error::Malformed(what)),
        }
    }

    fn expr(&mut self, min: u8) -> Result<Node, Error> {
        let outer = std::mem::take(&mut self.height);
        let mut lhs = self.unary()?;
        while let Some(&Tok::Op(c)) = self.peek() {
            let Some(l) = level(c).filter(|&l| l >= min) else {
                break;
            };
            self.i += 1;
            let rhs = self.expr(l + 1)?;
            self.height += 1;
            if self.height > MAX_HEIGHT {
                return Err(TOO_DEEP);
            }
            lhs = Node {
                tok: Tok::Op(c),
                args: vec![lhs, rhs],
            };
        }
        self.height = outer.max(self.height);
        Ok(lhs)
    }

    /// `-` is `2C` and `+` is `GetAsNumber` `68` in `06` (CAL-42a §2.4).
    fn unary(&mut self) -> Result<Node, Error> {
        if self.depth >= MAX_NESTING {
            return Err(TOO_DEEP);
        }
        self.depth += 1;
        let n = self.unary_in();
        self.depth -= 1;
        self.height += 1;
        n
    }

    fn unary_in(&mut self) -> Result<Node, Error> {
        let tok = match self.peek() {
            Some(Tok::Op(0x26)) => Tok::Op(codes::NEG),
            Some(Tok::Op(0x25)) => Tok::func(Code::Byte(codes::GET_AS_NUMBER)),
            Some(Tok::Op(codes::NOT)) => Tok::Op(codes::NOT),
            _ => return self.primary(),
        };
        self.i += 1;
        Ok(Node {
            tok,
            args: vec![self.unary()?],
        })
    }

    /// `[ n ]` after a field or a variable.
    fn repetition(&mut self) -> Result<Option<Node>, Error> {
        if !self.eat(&Tok::LBracket) {
            return Ok(None);
        }
        let n = self.expr(0)?;
        self.expect(&Tok::RBracket, "]")?;
        Ok(Some(n))
    }

    fn slot(&self, name: &str) -> Result<u16, Error> {
        let lw = name.to_lowercase();
        let s = self.scope.iter().rev().find(|s| s.0 == lw);
        Ok(s.ok_or_else(|| Error::Unresolved(name.to_string()))?.1)
    }

    fn primary(&mut self) -> Result<Node, Error> {
        let t = self.bump()?.clone();
        Ok(match t {
            Tok::Num(mut n) => {
                n.exponent = false;
                Node::leaf(Tok::Num(n))
            }
            // A line break typed inside quotes (U+E004 in `05`) is a space
            // in `06`, as FileMaker compiles it.
            Tok::Text(s) if s.as_str().contains('\u{E004}') => {
                Node::leaf(Tok::Text(Str::new(&s.as_str().replace('\u{E004}', " "))))
            }
            Tok::Text(_) | Tok::Const(_) => Node::leaf(t),
            Tok::LParen => {
                let e = self.expr(0)?;
                self.expect(&Tok::RParen, ")")?;
                e
            }
            // `field[n]` is `GetRepetition ( field ; n )` (CAL-42a §2.5).
            Tok::Field { flag, r, rep, .. } => match self.repetition()? {
                Some(n) => Node {
                    tok: Tok::func(Code::Byte(codes::GET_REPETITION)),
                    args: vec![
                        Node::leaf(Tok::Field {
                            whole: true,
                            flag,
                            r,
                            rep,
                        }),
                        n,
                    ],
                },
                None => Node::leaf(t),
            },
            // `$x[2]` is `E4` 2 `$x` (CAL-42a §2.3 v1.2).
            Tok::Var(_) => match self.repetition()? {
                Some(n) => Node {
                    tok: Tok::func(Code::Byte(codes::VAR_REP)),
                    args: vec![n, Node::leaf(t)],
                },
                None => Node::leaf(t),
            },
            Tok::Local(s) => Node::leaf(Tok::Slot(self.slot(s.as_str())?)),
            Tok::Custom { flag: _, id, .. } => {
                let args = match self.peek() {
                    Some(Tok::LParen) => self.plain_args()?,
                    _ => Vec::new(),
                };
                Node {
                    tok: Tok::Custom {
                        flag: codes::CALL_NEW,
                        count: Some(
                            u16::try_from(args.len()).map_err(|_| Error::Unsupported("count"))?,
                        ),
                        id,
                    },
                    args: args.into_iter().rev().collect(),
                }
            }
            Tok::Function {
                code: Code::Byte(codes::GET),
                ..
            } => {
                self.expect(&Tok::LParen, "(")?;
                let Tok::GetParam(c) = self.bump()?.clone() else {
                    return Err(Error::Malformed("Get parameter"));
                };
                self.expect(&Tok::RParen, ")")?;
                Node::leaf(Tok::Get(c))
            }
            Tok::Function {
                code: Code::Byte(codes::LET),
                ..
            } => self.let_()?,
            Tok::Function {
                code: Code::Byte(codes::WHILE),
                ..
            } => self.while_()?,
            // A JSON type constant (CAL-42b §4.3).
            Tok::Function { code, .. }
                if codes::function(code).is_none() && codes::function_name(code).is_some() =>
            {
                Node::leaf(Tok::func(code))
            }
            Tok::Function { code, .. } => self.call(code)?,
            _ => return Err(Error::Malformed("unexpected token")),
        })
    }

    /// `( a ; b … )` without groups.
    fn plain_args(&mut self) -> Result<Vec<Node>, Error> {
        self.args()?
            .into_iter()
            .map(|a| match a {
                Arg::One(n) => Ok(n),
                Arg::Group(_) => Err(Error::Unsupported("[ ] group in this function")),
            })
            .collect()
    }

    /// `( … )`: the arguments, each an expression or a `[ … ]` group.
    fn args(&mut self) -> Result<Vec<Arg>, Error> {
        self.expect(&Tok::LParen, "(")?;
        let mut out = Vec::new();
        if self.eat(&Tok::RParen) {
            return Ok(out);
        }
        loop {
            if self.eat(&Tok::LBracket) {
                let mut g = vec![self.expr(0)?];
                while self.eat(&Tok::Semi) {
                    g.push(self.expr(0)?);
                }
                self.expect(&Tok::RBracket, "]")?;
                out.push(Arg::Group(g));
            } else {
                out.push(Arg::One(self.expr(0)?));
            }
            if self.eat(&Tok::RParen) {
                return Ok(out);
            }
            self.expect(&Tok::Semi, ";")?;
        }
    }

    fn call(&mut self, code: Code) -> Result<Node, Error> {
        let f = codes::function(code).ok_or(Error::UnknownFunction(code))?;
        // A function without parameters is written without parentheses.
        let args = if codes::bare(f) && self.peek() != Some(&Tok::LParen) {
            Vec::new()
        } else if code == Code::Byte(codes::EVALUATE) {
            return self.evaluate();
        } else if matches!(f.name, "Substitute" | "JSONSetElement") {
            // A `[ ]` group: `19`, its count, its items last first
            // (CAL-42b v1.3 §2.7, V19).
            let mut out = Vec::new();
            for a in self.args()? {
                out.push(match a {
                    Arg::One(n) => n,
                    Arg::Group(mut g) => {
                        let tok = counted(Code::Byte(codes::GROUP), g.len())?;
                        g.reverse();
                        Node { tok, args: g }
                    }
                });
            }
            out
        } else {
            // A `[ ]` group is refused elsewhere (CAL-42b §2.6, §2.7).
            self.plain_args()?
        };
        let n = args.len();
        if code == Code::Byte(codes::CASE) {
            let (pairs, default) = (n / 2, n % 2 == 1);
            let mut out = args;
            if default {
                let d = out.pop().ok_or(Error::Malformed("Case"))?;
                out.extend([one()?, d]);
            }
            return Ok(Node {
                tok: counted(code, pairs + usize::from(default))?,
                args: out,
            });
        }
        let tok = match f.shape {
            Shape::A | Shape::C => {
                let ok = match code {
                    Code::Byte(codes::IF) => n == 2 || n == 3,
                    _ => n == f.arity,
                };
                if !ok {
                    return Err(Error::Unsupported("parameter count"));
                }
                Tok::func(code)
            }
            _ => counted(
                code,
                match code {
                    Code::Byte(codes::CHOOSE | codes::GET_FIELD) => n.saturating_sub(1),
                    _ => n,
                },
            )?,
        };
        let mut args: Vec<Node> = args
            .into_iter()
            .enumerate()
            .map(|(i, mut a)| {
                // `Lookup`'s field is a whole-field reference (CAL-42b
                // §2.6 v1.2: `E0 0001 17 …`).
                let lookup =
                    matches!(code, Code::Byte(codes::LOOKUP | codes::LOOKUP_NEXT)) && i == 0;
                if (f.whole_arg(i) || lookup)
                    && let Tok::Field { whole, .. } = &mut a.tok
                {
                    *whole = true;
                }
                a
            })
            .collect();
        if f.reversed {
            args.reverse();
        }
        if code == Code::Byte(codes::IF) && n == 2 {
            args.push(Node::leaf(Tok::Missing));
        }
        Ok(Node { tok, args })
    }

    /// `DC`, 1 + the trigger fields, `00 00`, the expression, the
    /// triggers in written order (CAL-42b §2.1 v1.2).
    fn evaluate(&mut self) -> Result<Node, Error> {
        let mut args = Vec::new();
        for (i, a) in self.args()?.into_iter().enumerate() {
            match (i, a) {
                (_, Arg::One(n)) => args.push(n),
                (1, Arg::Group(g)) => args.extend(g),
                _ => return Err(Error::Unsupported("[ ] group in Evaluate")),
            }
        }
        let tok = counted(Code::Byte(codes::EVALUATE), args.len())?;
        args.insert(0, Node::leaf(Tok::Word(0))); // 🔸 the `00 00`
        Ok(Node { tok, args })
    }

    /// A binding list: `[ b ; b … ]` or one binding. 🔸 An empty `[ ]` is a
    /// count of 0 (CAL-42b §2.1 shows none).
    fn bindings(
        &mut self,
        mut each: impl FnMut(&mut Self) -> Result<Node, Error>,
    ) -> Result<Vec<Node>, Error> {
        if !self.eat(&Tok::LBracket) {
            return Ok(vec![each(self)?]);
        }
        if self.eat(&Tok::RBracket) {
            return Ok(Vec::new());
        }
        let mut out = vec![each(self)?];
        while self.eat(&Tok::Semi) {
            out.push(each(self)?);
        }
        self.expect(&Tok::RBracket, "]")?;
        Ok(out)
    }

    /// The target of a binding, then `=`.
    fn target(&mut self) -> Result<Target, Error> {
        let t = self.bump()?.clone();
        let target = match t {
            Tok::Local(s) => Target::Local(s.as_str().to_lowercase()),
            Tok::Var(_) => Target::Var(Node::leaf(t), self.repetition()?),
            _ => return Err(Error::Malformed("binding name")),
        };
        self.expect(&Tok::Op(0x44), "=")?;
        Ok(target)
    }

    /// A `Let` binding, or a `While` initial one: a local name is its
    /// value and takes the next slot; a variable is `E3` value repetition
    /// variable and uses up a slot (CAL-42a §2.7). A name the list already
    /// binds is `E3` value 1 to the slot of its first binding, and uses up
    /// a slot too (v1.3, V18). 🔸 The slot is taken after the value, so a
    /// `Let` inside the value numbers from it.
    fn binding(&mut self) -> Result<Node, Error> {
        let target = self.target()?;
        let value = self.expr(0)?;
        let slot = self.take()?;
        Ok(match target {
            Target::Local(name) => match self.scope[self.list..].iter().find(|s| s.0 == name) {
                Some(&(_, first)) => assign(value, None, Node::leaf(Tok::Slot(first)))?,
                None => {
                    self.scope.push((name, slot));
                    value
                }
            },
            Target::Var(var, rep) => assign(value, rep, var)?,
        })
    }

    fn take(&mut self) -> Result<u16, Error> {
        let s = self.next;
        self.next = s
            .checked_add(1)
            .ok_or(Error::Unsupported("65 536 Let names"))?;
        Ok(s)
    }

    fn let_(&mut self) -> Result<Node, Error> {
        let mark = (self.scope.len(), self.next);
        self.expect(&Tok::LParen, "(")?;
        let list = std::mem::replace(&mut self.list, mark.0);
        let mut args = self.bindings(Self::binding)?;
        self.list = list;
        self.expect(&Tok::Semi, ";")?;
        let n = args.len();
        args.push(self.expr(0)?);
        self.expect(&Tok::RParen, ")")?;
        self.scope.truncate(mark.0);
        self.next = mark.1;
        Ok(Node {
            tok: counted(Code::Byte(codes::LET), n)?,
            args,
        })
    }

    /// `F8 00`, the count of initial bindings, the bindings, the
    /// condition, the count of loop bindings, the loop bindings, the result
    /// (CAL-42b v1.3 §2.1, [`codes::WHILE`]). The initial and loop lists
    /// are one binding list (CAL-42a v1.3 §2.7).
    fn while_(&mut self) -> Result<Node, Error> {
        let mark = (self.scope.len(), self.next);
        self.expect(&Tok::LParen, "(")?;
        let list = std::mem::replace(&mut self.list, mark.0);
        let init = self.bindings(Self::binding)?;
        self.expect(&Tok::Semi, ";")?;
        let cond = self.expr(0)?;
        self.expect(&Tok::Semi, ";")?;
        let logic = self.bindings(Self::binding)?;
        self.list = list;
        self.expect(&Tok::Semi, ";")?;
        let result = self.expr(0)?;
        self.expect(&Tok::RParen, ")")?;
        self.scope.truncate(mark.0);
        self.next = mark.1;
        let tok = counted(Code::Byte(codes::WHILE), init.len())?;
        let m = u16::try_from(logic.len()).map_err(|_| Error::Unsupported("count"))?;
        let mut args = init;
        args.extend([cond, Node::leaf(Tok::Count(m))]);
        args.extend(logic);
        args.push(result);
        Ok(Node { tok, args })
    }
}

enum Target {
    Local(String),
    Var(Node, Option<Node>),
}

/// `E3` value repetition target; no repetition is 1.
fn assign(value: Node, rep: Option<Node>, target: Node) -> Result<Node, Error> {
    Ok(Node {
        tok: Tok::func(Code::Byte(codes::ASSIGN)),
        args: vec![value, rep.map_or_else(one, Ok)?, target],
    })
}

/// A custom function call in final position is `1C` (SCH-07 §2.3 v1.3):
/// the whole formula, the result of a final `Let`, or a result of a final
/// `If`, `Case` (default included) or `Choose`.
fn tail(n: &mut Node) {
    let len = n.args.len();
    match &mut n.tok {
        Tok::Custom { flag, .. } => *flag = codes::CALL,
        Tok::Function {
            code: Code::Byte(c),
            ..
        } => {
            let at: Vec<usize> = match *c {
                codes::LET => vec![len.saturating_sub(1)],
                codes::IF => vec![1, 2],
                codes::CASE => (1..len).step_by(2).collect(),
                codes::CHOOSE => (1..len).collect(),
                _ => vec![],
            };
            for i in at {
                if let Some(a) = n.args.get_mut(i) {
                    tail(a);
                }
            }
        }
        _ => {}
    }
}
