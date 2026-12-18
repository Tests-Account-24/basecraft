//! Lexical structure (CAL-01 §2.1). The whole formula is tokenised up
//! front; a lexical error becomes an [`Tok::Err`] token so that the parser
//! reports it only when it reaches it (left to right).

use std::ops::Range;

#[derive(Clone, Debug, PartialEq)]
pub enum Tok {
    /// A valid numeric literal, as written (with `DEC`).
    Num(String),
    /// A text constant (escapes resolved) or `¶` outside text.
    Str(String),
    /// A name: words joined by spaces (`Clé primaire`, `a b`,
    /// `cal15_test::cD`), or a single keyword (`and`, `not` …).
    Word(String),
    /// Digits glued to name characters (`1_000`, `0x10`, `0.5` where `DEC`
    /// is `,`): read as a name. Its span is the part after the digits.
    Glued(String),
    /// `${…}`: a quoted field name.
    Quoted(String),
    /// `$name` or `$$name`, with its `$`.
    Var(String),
    Plus,
    Minus,
    Star,
    Slash,
    Caret,
    Amp,
    Cmp(Cmp),
    LParen,
    RParen,
    LBracket,
    RBracket,
    Semi,
    Comma,
    /// A lexical error code (1205, 1206, 1218).
    Err(u32),
    /// End of formula; its span runs from the end of the last token to the
    /// end of the text (the trailing blanks, §3.3 `1 = `).
    Eof,
}

/// A comparison. `≠`, `≤`, `≥` and their ASCII spellings `<>`, `<=`, `>=`
/// compare alike but are kept apart: a stored formula has a token for each
/// spelling (CAL-42a §2.4 v1.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cmp {
    Eq,
    Ne,
    Lt,
    Gt,
    Le,
    Ge,
    /// `<>`.
    NeAscii,
    /// `<=`.
    LeAscii,
    /// `>=`.
    GeAscii,
}

impl Cmp {
    /// The comparison without its spelling: `<>` → `Ne`, `<=` → `Le`,
    /// `>=` → `Ge`.
    pub fn base(self) -> Cmp {
        match self {
            Cmp::NeAscii => Cmp::Ne,
            Cmp::LeAscii => Cmp::Le,
            Cmp::GeAscii => Cmp::Ge,
            c => c,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Token {
    pub tok: Tok,
    /// Byte range in the formula.
    pub span: Range<usize>,
}

const NOT_NAME: &str = "+-*/^&=≠<>≤≥();,\"¶[]";

/// Characters that may appear in a name (`@`, `#`, `!`, `{`, `.`, `:` … do).
pub(crate) fn name_char(c: char) -> bool {
    !c.is_whitespace() && !NOT_NAME.contains(c)
}

pub(crate) fn is_keyword(w: &str) -> bool {
    matches!(w.to_lowercase().as_str(), "and" | "or" | "xor" | "not")
}

pub fn lex(src: &str, dec: char) -> Vec<Token> {
    let cs: Vec<(usize, char)> = src.char_indices().collect();
    let at = |i: usize| cs.get(i).map(|&(_, c)| c);
    let off = |i: usize| cs.get(i).map_or(src.len(), |&(o, _)| o);
    let text = |a: usize, b: usize| src[off(a)..off(b)].to_string();
    let digit = |i: usize| at(i).is_some_and(|c| c.is_ascii_digit());
    // A quoted part `${…}` inside a name runs to its `}` (`T::${a-b}`).
    let word = |i: &mut usize| {
        while let Some(c) = at(*i) {
            if c == '$' && at(*i + 1) == Some('{') {
                while at(*i).is_some_and(|c| c != '}') {
                    *i += 1;
                }
                *i = (*i + 1).min(cs.len());
            } else if name_char(c) {
                *i += 1;
            } else {
                break;
            }
        }
    };
    let digits = |i: &mut usize| {
        while digit(*i) {
            *i += 1;
        }
    };
    let (mut i, mut out, mut last_end) = (0, Vec::new(), 0);
    while i < cs.len() {
        let (start, c) = (i, cs[i].1);
        let next = at(i + 1);
        let mut span_start = start;
        let tok = match c {
            c if c.is_whitespace() => {
                i += 1;
                continue;
            }
            '/' if next == Some('/') => {
                while at(i).is_some_and(|c| c != '\r' && c != '\n') {
                    i += 1;
                }
                continue;
            }
            '/' if next == Some('*') => {
                // Block comments nest.
                let mut depth = 0;
                loop {
                    match (at(i), at(i + 1)) {
                        (None, _) => break,
                        (Some('/'), Some('*')) => {
                            depth += 1;
                            i += 2;
                        }
                        (Some('*'), Some('/')) => {
                            depth -= 1;
                            i += 2;
                            if depth == 0 {
                                break;
                            }
                        }
                        _ => i += 1,
                    }
                }
                if depth == 0 {
                    continue;
                }
                Tok::Err(1205)
            }
            '"' => {
                i += 1;
                let mut s = String::new();
                loop {
                    match (at(i), at(i + 1)) {
                        (None, _) | (Some('\\'), None) => {
                            i = cs.len();
                            break Tok::Err(1206);
                        }
                        (Some('"'), Some('"')) => {
                            s.push('"');
                            i += 2;
                        }
                        (Some('"'), _) => {
                            i += 1;
                            break Tok::Str(s);
                        }
                        (Some('\\'), Some(e)) => {
                            match e {
                                '"' | '\\' | '¶' => s.push(e),
                                _ => {
                                    s.push('\\');
                                    s.push(e);
                                }
                            }
                            i += 2;
                        }
                        (Some('¶'), _) => {
                            s.push('\r');
                            i += 1;
                        }
                        // A line break typed inside quotes is stored as
                        // U+E004; FileMaker's compiled form has a space.
                        (Some('\u{E004}'), _) => {
                            s.push(' ');
                            i += 1;
                        }
                        (Some(c), _) => {
                            s.push(c);
                            i += 1;
                        }
                    }
                }
            }
            '¶' => {
                i += 1;
                Tok::Str("\r".into())
            }
            c if c.is_ascii_digit() || (c == dec && digit(i + 1)) => {
                digits(&mut i);
                let mut bad = false;
                if at(i) == Some(dec) {
                    i += 1;
                    bad = !digit(i); // `5,` / `5.`: a literal ending with DEC
                    digits(&mut i);
                }
                if !bad && matches!(at(i), Some('e' | 'E')) {
                    let j = i + 1 + usize::from(matches!(at(i + 1), Some('+' | '-')));
                    if digit(j) {
                        i = j;
                        digits(&mut i);
                    } else if !at(i + 1).is_some_and(name_char) {
                        i += 1;
                        bad = true; // `1e`
                    }
                }
                if bad {
                    Tok::Err(1218)
                } else if at(i).is_some_and(name_char) {
                    span_start = i;
                    word(&mut i);
                    Tok::Glued(text(start, i))
                } else {
                    Tok::Num(text(start, i))
                }
            }
            '$' if next == Some('{') => {
                i += 2;
                let s = i;
                while at(i).is_some_and(|c| c != '}') {
                    i += 1;
                }
                let name = text(s, i);
                i = (i + 1).min(cs.len());
                if at(i) == Some(':') && at(i + 1) == Some(':') {
                    // A quoted table occurrence: `${T}::f`, one name.
                    word(&mut i);
                    Tok::Word(text(start, i))
                } else {
                    Tok::Quoted(name)
                }
            }
            '$' => {
                i += 1 + usize::from(next == Some('$'));
                word(&mut i);
                Tok::Var(text(start, i))
            }
            '+' | '-' | '*' | '/' | '^' | '&' | '(' | ')' | '[' | ']' | ';' | ',' | '=' | '≠'
            | '≤' | '≥' => {
                i += 1;
                match c {
                    '+' => Tok::Plus,
                    '-' => Tok::Minus,
                    '*' => Tok::Star,
                    '/' => Tok::Slash,
                    '^' => Tok::Caret,
                    '&' => Tok::Amp,
                    '(' => Tok::LParen,
                    ')' => Tok::RParen,
                    '[' => Tok::LBracket,
                    ']' => Tok::RBracket,
                    ';' => Tok::Semi,
                    ',' => Tok::Comma,
                    '=' => Tok::Cmp(Cmp::Eq),
                    '≠' => Tok::Cmp(Cmp::Ne),
                    '≤' => Tok::Cmp(Cmp::Le),
                    _ => Tok::Cmp(Cmp::Ge),
                }
            }
            '<' | '>' => {
                i += 1;
                let two = |i: &mut usize, t| {
                    *i += 1;
                    Tok::Cmp(t)
                };
                match (c, next) {
                    ('<', Some('>')) => two(&mut i, Cmp::NeAscii),
                    ('<', Some('=')) => two(&mut i, Cmp::LeAscii),
                    ('>', Some('=')) => two(&mut i, Cmp::GeAscii),
                    ('<', _) => Tok::Cmp(Cmp::Lt),
                    _ => Tok::Cmp(Cmp::Gt),
                }
            }
            _ => {
                // A name: words separated by blanks join, except keywords
                // and words starting with a digit or `$`.
                word(&mut i);
                if !is_keyword(&text(start, i)) {
                    loop {
                        let mut j = i;
                        while matches!(at(j), Some(' ' | '\t')) {
                            j += 1;
                        }
                        let joins = j > i
                            && at(j)
                                .is_some_and(|c| name_char(c) && !c.is_ascii_digit() && c != '$');
                        if !joins {
                            break;
                        }
                        let mut k = j;
                        word(&mut k);
                        if is_keyword(&text(j, k)) {
                            break;
                        }
                        i = k;
                    }
                }
                Tok::Word(text(start, i))
            }
        };
        out.push(Token {
            tok,
            span: off(span_start)..off(i),
        });
        last_end = off(i);
    }
    out.push(Token {
        tok: Tok::Eof,
        span: last_end..src.len(),
    });
    out
}
