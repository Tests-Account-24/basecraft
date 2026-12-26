//! The executable form `06` as a tree (§2.5: prefix order), and what the
//! source form `05` tells about it: the parameter counts of functions whose
//! `06` arity is unknown, and the Let names `06` replaces by slots.

use crate::Error;
use crate::codes::{self, Code, Shape};
use crate::token::{Form, MAX_DEPTH, Tok, decode, encode};
use std::collections::BTreeMap;

/// An operator or function with its operands in stored order, or a leaf.
/// An unknown function is `Node { tok: Function { code, count }, args }`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Node {
    pub tok: Tok,
    pub args: Vec<Node>,
}

impl Node {
    pub fn leaf(tok: Tok) -> Self {
        Node { tok, args: vec![] }
    }

    /// The tokens in prefix order.
    pub fn tokens(&self) -> Vec<Tok> {
        let mut out = Vec::new();
        self.push(&mut out);
        out
    }
    fn push(&self, out: &mut Vec<Tok>) {
        out.push(self.tok.clone());
        for a in &self.args {
            a.push(out);
        }
    }

    /// The `06` bytes.
    pub fn encode(&self) -> Result<Vec<u8>, Error> {
        encode(&self.tokens(), Form::Exec)
    }
}

/// The number of stored operands of a function token (CAL-42b §2.1).
/// With a count: `Let` its bindings + the body; `Case` 2 per pair (the
/// default is a pair whose test is the constant 1); `Choose` and
/// `GetField` the index + the count; `Evaluate` its [`Tok::Word`] + the
/// count; every other code the count itself.
fn function_args(
    code: Code,
    count: Option<u16>,
    hints: &BTreeMap<u8, usize>,
) -> Result<usize, Error> {
    let f = codes::function(code);
    match code {
        Code::Byte(codes::ASSIGN) => return Ok(3),
        Code::Byte(codes::VAR_REP) => return Ok(2),
        _ => {}
    }
    if let Some(n) = count {
        let n = usize::from(n);
        return Ok(match code {
            Code::Byte(codes::LET | codes::CHOOSE | codes::GET_FIELD | codes::EVALUATE) => n + 1,
            Code::Byte(codes::CASE) => 2 * n,
            _ => n,
        });
    }
    if let Some(n) = code.fixed_arity() {
        return Ok(n);
    }
    match (code, f) {
        // `If` always stores its else, `00` when absent.
        (Code::Byte(codes::IF), _) => Ok(3),
        (_, Some(f)) if f.shape == Shape::A => Ok(f.arity),
        (Code::Byte(b), None) => hints.get(&b).copied().ok_or(Error::UnknownFunction(code)),
        _ => Err(Error::Malformed("missing count")),
    }
}

/// Parses `06`. `hints` gives the operand count of function codes that
/// CAL-42a does not list ([`arity_hints`]); without one such a code is
/// [`Error::UnknownFunction`].
pub fn parse_exec(bytes: &[u8], hints: &BTreeMap<u8, usize>) -> Result<Node, Error> {
    let toks = decode(bytes, Form::Exec)?;
    let mut it = toks.into_iter();
    let node = build(&mut it, hints, 0)?;
    match it.next() {
        None => Ok(node),
        Some(_) => Err(Error::Malformed("bytes after the expression")),
    }
}

fn build(
    it: &mut impl Iterator<Item = Tok>,
    hints: &BTreeMap<u8, usize>,
    depth: usize,
) -> Result<Node, Error> {
    if depth > MAX_DEPTH {
        return Err(Error::Malformed("nested too deeply"));
    }
    let depth = depth + 1;
    let tok = it.next().ok_or(Error::Truncated)?;
    if let Tok::Function {
        code: Code::Byte(codes::WHILE),
        count: Some(k),
    } = tok
    {
        // The initial bindings and the condition, the loop count, the
        // loop bindings and the result (see [`codes::WHILE`]).
        let mut args = Vec::new();
        for _ in 0..=k {
            args.push(build(it, hints, depth)?);
        }
        let Some(Tok::Count(m)) = it.next() else {
            return Err(Error::Malformed("While count"));
        };
        args.push(Node::leaf(Tok::Count(m)));
        for _ in 0..=m {
            args.push(build(it, hints, depth)?);
        }
        return Ok(Node { tok, args });
    }
    let n = operands(&tok, hints)?;
    let args = (0..n)
        .map(|_| build(it, hints, depth))
        .collect::<Result<_, _>>()?;
    Ok(Node { tok, args })
}

/// The operand count of a token in `06` (not `While`'s, see [`build`]).
pub(crate) fn operands(tok: &Tok, hints: &BTreeMap<u8, usize>) -> Result<usize, Error> {
    Ok(match tok {
        Tok::Num(_)
        | Tok::Text(_)
        | Tok::Field { .. }
        | Tok::Var(_)
        | Tok::Slot(_)
        | Tok::Get(_)
        | Tok::Const(_)
        | Tok::Local(_)
        | Tok::Missing
        | Tok::Count(_)
        | Tok::Word(_) => 0,
        Tok::Op(c) if *c == codes::NEG || *c == codes::NOT => 1,
        Tok::Op(_) => 2,
        Tok::Function { code, count } => function_args(*code, *count, hints)?,
        Tok::Custom { count: Some(n), .. } => usize::from(*n),
        Tok::Custom { .. } => return Err(Error::Malformed("call without count in 06")),
        _ => return Err(Error::Malformed("source-only token in 06")),
    })
}

/// The next token that is not whitespace or a comment, from `i`.
pub(crate) fn next_sig(toks: &[Tok], mut i: usize) -> Option<usize> {
    while toks.get(i)?.is_trivia() {
        i += 1;
    }
    Some(i)
}

/// From `05`: the parameter count of each function code CAL-42a does not
/// list, when every call of it in the formula has the same count.
pub fn arity_hints(source: &[Tok]) -> BTreeMap<u8, usize> {
    let mut seen: BTreeMap<u8, Option<usize>> = BTreeMap::new();
    for (i, t) in source.iter().enumerate() {
        let Tok::Function { code, .. } = t else {
            continue;
        };
        let Code::Byte(code) = code else { continue };
        if codes::function(Code::Byte(*code)).is_some() {
            continue;
        }
        let Some(open) = next_sig(source, i + 1).filter(|&j| source[j] == Tok::LParen) else {
            continue;
        };
        let (mut depth, mut seps) = (0usize, 0);
        for t in &source[open..] {
            match t {
                Tok::LParen | Tok::LBracket => depth += 1,
                Tok::RParen | Tok::RBracket => depth = depth.saturating_sub(1),
                Tok::Semi if depth == 1 => seps += 1,
                _ => {}
            }
            if depth == 0 {
                break;
            }
        }
        let empty = next_sig(source, open + 1).is_some_and(|j| source[j] == Tok::RParen);
        let n = if empty { 0 } else { seps + 1 };
        let e = seen.entry(*code).or_insert(Some(n));
        if *e != Some(n) {
            *e = None;
        }
    }
    seen.into_iter()
        .filter_map(|(c, n)| Some((c, n?)))
        .collect()
}

/// From `05`: the Let names in order of definition (the `0B` tokens in a
/// definition place: a `Let`'s bindings, a `While`'s initial and loop
/// bindings), lower-cased as cal01 holds them.
pub fn let_names(source: &[Tok]) -> Vec<String> {
    enum Frame {
        /// A `Let` or `While` call: its argument number, and whether that
        /// argument is a binding list.
        Call {
            is_while: bool,
            arg: u8,
            defs: bool,
        },
        List,
        Other,
    }
    let mut frames: Vec<Frame> = Vec::new();
    let (mut names, mut def_pos) = (Vec::new(), false);
    let mut let_next: Option<bool> = None;
    for t in source.iter().filter(|t| !t.is_trivia()) {
        match t {
            Tok::Function {
                code: Code::Byte(c @ (codes::LET | codes::WHILE)),
                ..
            } => {
                let_next = Some(*c == codes::WHILE);
                def_pos = false;
                continue;
            }
            Tok::LParen => {
                frames.push(match let_next {
                    Some(is_while) => Frame::Call {
                        is_while,
                        arg: 0,
                        defs: true,
                    },
                    None => Frame::Other,
                });
                def_pos = let_next.is_some();
            }
            Tok::LBracket => {
                let list = def_pos && matches!(frames.last(), Some(Frame::Call { defs: true, .. }));
                frames.push(if list { Frame::List } else { Frame::Other });
                def_pos = list;
            }
            Tok::Semi => match frames.last_mut() {
                Some(Frame::List) => def_pos = true,
                Some(Frame::Call {
                    is_while,
                    arg,
                    defs,
                }) => {
                    *arg = arg.saturating_add(1);
                    *defs = *is_while && *arg == 2;
                    def_pos = *defs;
                }
                _ => {}
            },
            Tok::RParen | Tok::RBracket => {
                frames.pop();
                def_pos = false;
            }
            Tok::Local(s) if def_pos => {
                names.push(s.as_str().to_lowercase());
                def_pos = false;
            }
            _ => def_pos = false,
        }
        let_next = None;
    }
    names
}
