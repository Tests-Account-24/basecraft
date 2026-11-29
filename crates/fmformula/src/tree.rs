//! The executable form `06` as a tree (§2.5: prefix order), and what the
//! source form `05` tells about it: the parameter counts of functions whose
//! `06` arity is unknown, and the Let names `06` replaces by slots.

use crate::Error;
use crate::codes::{self, Arity};
use crate::token::{Form, Tok, decode, encode};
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

/// The number of stored operands after a counted code (§2.5): `Let` its
/// bindings + the body; `Case` 2 per pair (🔸 the default is a pair whose
/// test is the constant 1); `List` and unknown codes the count itself.
fn counted_args(code: u8, n: usize) -> usize {
    match code {
        codes::LET => n + 1,
        codes::CASE => 2 * n,
        _ => n,
    }
}

/// Parses `06`. `hints` gives the operand count of function codes that
/// CAL-42a does not list ([`arity_hints`]); without one such a code is
/// [`Error::UnknownFunction`].
pub fn parse_exec(bytes: &[u8], hints: &BTreeMap<u8, usize>) -> Result<Node, Error> {
    let toks = decode(bytes, Form::Exec)?;
    let mut it = toks.into_iter();
    let node = build(&mut it, hints)?;
    match it.next() {
        None => Ok(node),
        Some(_) => Err(Error::Malformed("bytes after the expression")),
    }
}

fn build(it: &mut impl Iterator<Item = Tok>, hints: &BTreeMap<u8, usize>) -> Result<Node, Error> {
    let tok = it.next().ok_or(Error::Truncated)?;
    let n = match &tok {
        Tok::Num(_)
        | Tok::Text(_)
        | Tok::Field { .. }
        | Tok::Var(_)
        | Tok::Slot(_)
        | Tok::Get(_)
        | Tok::Const(_)
        | Tok::Local(_) => 0,
        Tok::Op(c) if *c == codes::NEG || *c == codes::NOT => 1,
        Tok::Op(_) => 2,
        Tok::Function {
            code,
            count: Some(n),
        } => counted_args(*code, usize::from(*n)),
        Tok::Function { code, count: None } => match codes::function(*code) {
            Some((_, Arity::Fixed(n))) => n,
            Some((_, Arity::Counted)) => return Err(Error::Malformed("missing count")),
            None => *hints.get(code).ok_or(Error::UnknownFunction(*code))?,
        },
        _ => return Err(Error::Malformed("source-only token in 06")),
    };
    let args = (0..n).map(|_| build(it, hints)).collect::<Result<_, _>>()?;
    Ok(Node { tok, args })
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
        if codes::function(*code).is_some() {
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
/// definition place), lower-cased as cal01 holds them.
pub fn let_names(source: &[Tok]) -> Vec<String> {
    #[derive(PartialEq)]
    enum Frame {
        Let { defs: bool },
        List,
        Other,
    }
    let mut frames: Vec<Frame> = Vec::new();
    let (mut names, mut def_pos, mut let_next) = (Vec::new(), false, false);
    for t in source.iter().filter(|t| !t.is_trivia()) {
        match t {
            Tok::Function {
                code: codes::LET, ..
            } => {
                let_next = true;
                def_pos = false;
                continue;
            }
            Tok::LParen => {
                frames.push(if let_next {
                    Frame::Let { defs: true }
                } else {
                    Frame::Other
                });
                def_pos = let_next;
            }
            Tok::LBracket => {
                let list = def_pos && frames.last() == Some(&Frame::Let { defs: true });
                frames.push(if list { Frame::List } else { Frame::Other });
                def_pos = list;
            }
            Tok::Semi => match frames.last_mut() {
                Some(Frame::List) => def_pos = true,
                Some(Frame::Let { defs }) => *defs = false,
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
        let_next = false;
    }
    names
}
