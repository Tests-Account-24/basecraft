//! Formula text ↔ the source form `05`, and [`compile`]: text → both forms.

use crate::codes::{self, Code};
use crate::token::{BRACED_FIELD, BRACED_OCCURRENCE, Form, Num, QUALIFIED, Str, Tok, encode};
use crate::{Error, Names};
use cal01::lex::{is_keyword, lex, name_char, name_end, split_name, word_end};
use cal01::{Context, LocaleElements, Value};

/// Both stored forms of a formula text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Compiled {
    pub source: Vec<u8>,
    pub exec: Vec<u8>,
}

/// cal01's parse-time name resolution through [`Names`].
pub(crate) struct Resolve<'a>(pub(crate) &'a dyn Names);

impl Context for Resolve<'_> {
    /// 🔸 Any unknown name is 102 (cal01 reports it as 106 at entry).
    fn field(&self, table: Option<&str>, name: &str) -> Result<Value, u32> {
        // `True` and `False` are constants (CAL-42a §2.3, CAL-42b §2.6).
        if table.is_none() && codes::constant_named(name).is_some() {
            return Ok(Value::empty());
        }
        self.0
            .field_id(table, name)
            .map(|_| Value::empty())
            .ok_or(102)
    }
    /// CAL-42b §2.6 v1.2: `Lookup` is accepted on any occurrence, related
    /// or not.
    fn is_related(&self, _table: &str) -> bool {
        true
    }
    /// A function of CAL-42b (§4.1, §4.3) that cal01 does not hold: its
    /// accepted form's count, exact for the fixed shapes A and C. 🔸 A
    /// counted shape (B, D, E) stores any count: from that count up.
    fn extra_function(&self, name: &str) -> Option<(&'static str, usize, usize)> {
        let f = codes::function_named(name)?;
        let most = match f.shape {
            codes::Shape::A | codes::Shape::C => f.arity,
            _ => usize::MAX,
        };
        Some((f.name, f.arity, most))
    }
    /// The 138 `Get` parameters of CAL-42b §4.2.
    fn extra_get(&self, param: &str) -> Option<&'static str> {
        codes::get_code(param).and_then(codes::get_param)
    }
    fn variable(&self, _: &str, _: i64) -> Value {
        Value::empty()
    }
    fn set_variable(&mut self, _: &str, _: i64, _: Value) {}
    fn get(&self, _: &str) -> Value {
        Value::empty()
    }
    fn current_year(&self) -> i32 {
        2026
    }
    /// Only the name and parameter count matter to the parser.
    fn custom_function(&self, name: &str) -> Option<cal01::CustomFunction> {
        let (id, n) = self.0.custom_function_id(name)?;
        Some(cal01::CustomFunction {
            name: self.0.custom_function_name(id)?,
            params: vec![String::new(); n],
            body: String::new(),
        })
    }
}

/// Compiles a formula text: `06` from cal01's parse of it, `05` from
/// [`lex_source`], so whitespace and comments are kept.
pub fn compile(
    src: &str,
    loc: &'static LocaleElements,
    names: &dyn Names,
) -> Result<Compiled, Error> {
    // A name the store cannot write: cal01's entry error comes first when
    // there is one (the first error stops the check, SCH-03 §2.7).
    let toks = lex_source(src, loc, names).map_err(|e| {
        cal01::parse_function(src, &names.parameters(), loc, &Resolve(names))
            .map_or_else(Error::Syntax, |_| e)
    })?;
    // A formula that is only comments: `06` = `00` (CAL-42a §2.4 v1.2).
    if !toks.iter().all(Tok::is_trivia) {
        cal01::parse_function(src, &names.parameters(), loc, &Resolve(names))
            .map_err(Error::Syntax)?;
    }
    Ok(Compiled {
        source: encode(&toks, Form::Source)?,
        exec: encode(
            &crate::exec_of_source(&toks, &names.parameters())?,
            Form::Exec,
        )?,
    })
}

/// A lexed piece: a finished token, or a name still to classify.
enum Raw {
    Tok(Tok),
    Word(String),
}

/// The CAL-01 §2.1 lexical rules, keeping blanks and comments.
fn raw(src: &str, dec: char) -> Result<Vec<Raw>, Error> {
    let cs: Vec<char> = src.chars().collect();
    let at = |i: usize| cs.get(i).copied();
    let text = |a: usize, b: usize| cs[a..b].iter().collect::<String>();
    let digit = |i: usize| at(i).is_some_and(|c| c.is_ascii_digit());
    let digits_end = |mut i: usize| {
        while digit(i) {
            i += 1;
        }
        i
    };
    let (mut i, mut out) = (0, Vec::new());
    while i < cs.len() {
        let (start, c, next) = (i, cs[i], at(i + 1));
        let t = match c {
            c if c.is_whitespace() => {
                while at(i).is_some_and(char::is_whitespace) {
                    i += 1;
                }
                // 🔸 One token per run of blanks; line breaks as CR.
                Tok::Space(Str::new(&fmstore::text::fm_line_breaks(&text(start, i))))
            }
            '/' if next == Some('/') => {
                i += 2;
                while at(i).is_some_and(|c| c != '\r' && c != '\n') {
                    i += 1;
                }
                // CAL-42a §2.4 v1.2: the line break that ends the comment
                // is part of its text, as CR.
                let mut s = text(start + 2, i);
                if let Some(c) = at(i) {
                    i += 1 + usize::from(c == '\r' && at(i + 1) == Some('\n'));
                    s.push('\r');
                }
                Tok::Line(Str::new(&s))
            }
            '/' if next == Some('*') => {
                let mut depth = 0;
                loop {
                    match (at(i), at(i + 1)) {
                        (None, _) => return Err(Error::Malformed("unterminated comment")),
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
                Tok::Block(Str::new(&text(start + 2, i - 2)))
            }
            '"' => {
                i += 1;
                let mut s = String::new();
                loop {
                    match (at(i), at(i + 1)) {
                        (None, _) | (Some('\\'), None) => {
                            return Err(Error::Malformed("unterminated text"));
                        }
                        (Some('"'), Some('"')) => {
                            s.push('"');
                            i += 2;
                        }
                        (Some('"'), _) => {
                            i += 1;
                            break;
                        }
                        (Some('\\'), Some(e)) => {
                            if !matches!(e, '"' | '\\' | '¶') {
                                s.push('\\');
                            }
                            s.push(e);
                            i += 2;
                        }
                        (Some('¶'), _) => {
                            s.push('\r');
                            i += 1;
                        }
                        (Some(c), _) => {
                            s.push(c);
                            i += 1;
                        }
                    }
                }
                Tok::Text(Str::new(&s))
            }
            '¶' => {
                i += 1;
                Tok::Const(codes::PILCROW)
            }
            c if c.is_ascii_digit() || (c == dec && digit(i + 1)) => {
                i = digits_end(i);
                let int = text(start, i);
                let mut frac = String::new();
                if at(i) == Some(dec) {
                    let f = i + 1;
                    i = digits_end(f);
                    frac = text(f, i);
                }
                let mut exp = None;
                if matches!(at(i), Some('e' | 'E')) {
                    let j = i + 1 + usize::from(matches!(at(i + 1), Some('+' | '-')));
                    if digit(j) {
                        let e = digits_end(j);
                        exp = Some(text(i + 1, e).parse().unwrap_or(i64::MAX));
                        i = e;
                    }
                }
                if at(i).is_some_and(name_char) {
                    // Digits glued to a name: a name (`1_000`).
                    i = word_end(&at, i);
                    out.push(Raw::Word(text(start, i)));
                    continue;
                }
                let byte = |i: usize| cs[..i].iter().map(|c| c.len_utf8()).sum();
                Tok::Num(number(&int, &frac, exp).map_err(|_| {
                    Error::Syntax(cal01::SyntaxError {
                        code: 1218,
                        span: byte(start)..byte(i),
                    })
                })?)
            }
            '$' if next == Some('{') => {
                while at(i).is_some_and(|c| c != '}') {
                    i += 1;
                }
                i = (i + 1).min(cs.len());
                if at(i) == Some(':') && at(i + 1) == Some(':') {
                    i = name_end(&at, i); // `${T}::f`, one name
                }
                out.push(Raw::Word(text(start, i)));
                continue;
            }
            '$' => {
                i = word_end(&at, i + 1 + usize::from(next == Some('$')));
                Tok::Var(Str::new(&text(start, i)))
            }
            '(' | ')' | '[' | ']' | ';' | ',' => {
                i += 1;
                match c {
                    '(' => Tok::LParen,
                    ')' => Tok::RParen,
                    '[' => Tok::LBracket,
                    ']' => Tok::RBracket,
                    // 🔸 `,` as a separator is stored as `03` too.
                    _ => Tok::Semi,
                }
            }
            '<' | '>' if matches!((c, next), ('<', Some('>' | '=')) | ('>', Some('='))) => {
                i += 2;
                Tok::Op(match (c, next) {
                    // CAL-42a §2.4 v1.1: the spelling typed is kept.
                    ('<', Some('>')) => 0x45,
                    ('<', _) => 0x42,
                    _ => 0x47,
                })
            }
            '+' | '-' | '*' | '/' | '^' | '&' | '=' | '≠' | '<' | '>' | '≤' | '≥' => {
                i += 1;
                Tok::Op(match c {
                    '+' => 0x25,
                    '-' => 0x26,
                    '*' => 0x27,
                    '/' => 0x28,
                    '^' => 0x29,
                    '&' => 0x50,
                    '=' => 0x44,
                    '≠' => 0x46,
                    '<' => 0x41,
                    '>' => 0x49,
                    '≤' => 0x43,
                    _ => 0x48,
                })
            }
            _ => {
                i = name_end(&at, i);
                if i == start {
                    return Err(Error::Malformed("unexpected character"));
                }
                out.push(Raw::Word(text(start, i)));
                continue;
            }
        };
        out.push(Raw::Tok(t));
    }
    Ok(out)
}

/// A literal `int,frac e exp` as a constant (§2.3), flagged as written
/// with an exponent.
fn number(int: &str, frac: &str, exp: Option<i64>) -> Result<Num, Error> {
    // 🔸 CAL-D3 R3: an exponent of at most 799; refused before the zeros
    // are written out.
    if exp.is_some_and(|e| e.unsigned_abs() > 799) {
        return Err(Error::Unsupported("number"));
    }
    let digits = format!("{int}{frac}");
    let point = int.len() as i64 + exp.unwrap_or(0);
    let (i, f) = if point <= 0 {
        (
            String::new(),
            format!("{}{digits}", "0".repeat((-point) as usize)),
        )
    } else if point as usize >= digits.len() {
        (
            format!("{digits}{}", "0".repeat(point as usize - digits.len())),
            String::new(),
        )
    } else {
        let (a, b) = digits.split_at(point as usize);
        (a.to_string(), b.to_string())
    };
    Num::from_digits(&i, &f, exp.is_some()).ok_or(Error::Unsupported("number"))
}

#[derive(Clone, Copy, PartialEq)]
enum Frame {
    Paren,
    Bracket,
    Get,
    /// A `Let ( … )` or `While ( … )`; `defs` while in a definition list
    /// (a `While`'s initial list and its loop list, its argument 2), `arg`
    /// the argument number.
    Let {
        defs: bool,
        is_while: bool,
        arg: u8,
    },
    /// The `[ … ]` definitions of a `Let`.
    Defs,
}

/// The `05` tokens of a formula text: names are classified as functions,
/// `Get` parameters, Let names (`0B`, in definitions and references) or
/// fields ([`Names::field_id`]).
pub fn lex_source(src: &str, loc: &LocaleElements, names: &dyn Names) -> Result<Vec<Tok>, Error> {
    let raw = raw(src, loc.decimal_sep)?;
    let sig = |from: usize| {
        raw[from..]
            .iter()
            .find(|r| !matches!(r, Raw::Tok(t) if t.is_trivia()))
    };
    // Each frame: its kind, the scope length and the pending Let name of
    // the enclosing frame, both restored when it closes.
    let mut frames: Vec<(Frame, usize, Option<String>)> = Vec::new();
    // A custom function's parameters are Let names throughout (SCH-07 §2.2).
    let params = names
        .parameters()
        .iter()
        .map(|p| p.to_lowercase())
        .collect();
    let (mut scope, mut pending): (Vec<String>, _) = (params, None::<String>);
    let (mut next_frame, mut def_here) = (Frame::Paren, false);
    let mut out = Vec::new();
    for (i, r) in raw.iter().enumerate() {
        let t = match r {
            Raw::Tok(t) if t.is_trivia() => {
                out.push(t.clone());
                continue;
            }
            Raw::Tok(t) => t.clone(),
            Raw::Word(w) => {
                let lw = w.to_lowercase();
                let next_paren = matches!(sig(i + 1), Some(Raw::Tok(Tok::LParen)));
                if def_here {
                    pending = Some(lw);
                    Tok::Local(Str::new(w))
                } else if scope.contains(&lw) {
                    Tok::Local(Str::new(w))
                } else if is_keyword(&lw) {
                    Tok::Op(match lw.as_str() {
                        "and" => 0x1F,
                        "or" => 0x20,
                        "xor" => 0x21,
                        _ => codes::NOT,
                    })
                } else if frames.last().is_some_and(|f| f.0 == Frame::Get) {
                    Tok::GetParam(
                        codes::get_code(w)
                            .ok_or(Error::Unsupported("Get parameter not in CAL-42b"))?,
                    )
                } else if let (true, None, Some((id, _))) = (
                    next_paren,
                    codes::function_named(w).filter(|_| lw != "get"),
                    names.custom_function_id(w),
                ) {
                    // Built-in names first, then the custom functions.
                    Tok::Custom {
                        flag: codes::CALL_NEW,
                        count: None,
                        id,
                    }
                } else if next_paren {
                    let code = match lw.as_str() {
                        "get" => Code::Byte(codes::GET),
                        _ => {
                            codes::function_named(w)
                                .ok_or(Error::Unsupported("function not in CAL-42b"))?
                                .code
                        }
                    };
                    // 🔸 `While` names its variables as `Let` does.
                    next_frame = match code {
                        Code::Byte(c @ (codes::LET | codes::WHILE)) => Frame::Let {
                            defs: true,
                            is_while: c == codes::WHILE,
                            arg: 0,
                        },
                        Code::Byte(codes::GET) => Frame::Get,
                        _ => Frame::Paren,
                    };
                    Tok::func(code)
                } else if lw == "pi" {
                    Tok::Const(codes::PI)
                } else if let Some(c) = codes::constant_named(w) {
                    // `True`, `False`, the styles, the JSON types
                    // (CAL-42b §4.3 v1.2).
                    c
                } else if let Some(f) = codes::function_named(w).filter(|f| codes::bare(f)) {
                    // `Random`, `Self`, `WindowNames`: written without
                    // parentheses.
                    Tok::func(f.code)
                } else if let Some((id, _)) = names.custom_function_id(w) {
                    // 🔸 Before a field of the same name, as cal01 does.
                    Tok::Custom {
                        flag: codes::CALL_NEW,
                        count: None,
                        id,
                    }
                } else {
                    let (table, name) = split_name(w);
                    let r = names
                        .field_id(table, name)
                        .ok_or_else(|| Error::Unresolved(w.clone()))?;
                    // 🔸 CAL-D3 R7: how each name was written is kept.
                    let mut flag = 0;
                    if w.ends_with(&format!("${{{name}}}")) {
                        flag |= BRACED_FIELD;
                    }
                    if let Some(t) = table {
                        flag |= QUALIFIED;
                        if w.starts_with(&format!("${{{t}}}")) {
                            flag |= BRACED_OCCURRENCE;
                        }
                    }
                    Tok::Field {
                        whole: false,
                        flag,
                        r,
                        rep: 1,
                    }
                }
            }
        };
        def_here = false;
        match &t {
            Tok::LParen => {
                let f = std::mem::replace(&mut next_frame, Frame::Paren);
                frames.push((f, scope.len(), pending.take()));
                def_here = matches!(f, Frame::Let { .. })
                    && !matches!(sig(i + 1), Some(Raw::Tok(Tok::LBracket)));
            }
            Tok::LBracket => {
                // After a variable or a field, a repetition.
                let list = matches!(
                    out.iter().rev().find(|t: &&Tok| !t.is_trivia()),
                    Some(Tok::LParen | Tok::Semi)
                );
                let defs =
                    list && matches!(frames.last(), Some((Frame::Let { defs: true, .. }, ..)));
                frames.push((
                    if defs { Frame::Defs } else { Frame::Bracket },
                    scope.len(),
                    pending.take(),
                ));
                def_here = defs;
            }
            Tok::Semi => match frames.last_mut() {
                Some((Frame::Defs, ..)) => {
                    scope.extend(pending.take());
                    def_here = true;
                }
                // A `While`'s loop list defines its new names too
                // (CAL-42a v1.3 §2.7).
                Some((
                    Frame::Let {
                        defs,
                        is_while,
                        arg,
                    },
                    ..,
                )) => {
                    scope.extend(pending.take());
                    *arg = arg.saturating_add(1);
                    *defs = *is_while && *arg == 2;
                    def_here = *defs && !matches!(sig(i + 1), Some(Raw::Tok(Tok::LBracket)));
                }
                _ => {}
            },
            Tok::RBracket => {
                if let Some((f, _, outer)) = frames.pop() {
                    if f == Frame::Defs {
                        scope.extend(pending.take());
                        if let Some((Frame::Let { defs, .. }, ..)) = frames.last_mut() {
                            *defs = false;
                        }
                    }
                    pending = outer;
                }
            }
            Tok::RParen => {
                if let Some((f, mark, outer)) = frames.pop() {
                    if matches!(f, Frame::Let { .. }) {
                        scope.truncate(mark);
                    }
                    pending = outer;
                }
            }
            _ => {}
        }
        out.push(t);
    }
    Ok(out)
}

/// A field reference as formula text: each name is written `${name}` when
/// `flag` says it was typed so, or when the bare one would read as something
/// else (CAL-01 §2.1): it holds an operator, starts with a digit, is a
/// keyword, a constant, a function written without `(`, or one of `taken`
/// (lower case). 🔸 When FileMaker quotes by itself was not observed.
///
/// A name the resolver quoted itself, and the « … Missing » markers, stay
/// as they are.
// ponytail: `}` has no escape: a name holding one next to an operator is
// written so that it is refused, not misread.
pub fn field_text(
    flag: u8,
    table: Option<&str>,
    name: &str,
    loc: &LocaleElements,
    taken: &dyn Fn(&str) -> bool,
) -> String {
    // `s`, written between `a` and `b`, is read back as one name.
    let part = |a: &str, s: &str, b: &str, typed: bool, free: bool| {
        let whole = format!("{a}{s}{b}");
        let one = || {
            let toks = lex(&whole, loc.decimal_sep);
            matches!(&toks[0].tok, cal01::lex::Tok::Word(w) if *w == whole)
        };
        let typed = typed && !s.contains('}');
        if s.starts_with("${") && s.ends_with('}')
            || s.ends_with(" Missing>")
            || (free && !typed && one())
        {
            s.to_string()
        } else {
            format!("${{{s}}}")
        }
    };
    let braced = flag & BRACED_FIELD != 0;
    match table {
        Some(t) => {
            let occurrence = flag & BRACED_OCCURRENCE != 0;
            // 🔸 CAL-D10 R4: after `::`, a `$` ends the name.
            let (t_free, free) = (!t.contains("::"), !name.contains('$'));
            format!(
                "{}::{}",
                part("", t, "::x", occurrence, t_free),
                part("x::", name, "", braced, free)
            )
        }
        None => {
            let lw = name.to_lowercase();
            let free = !name.contains("::")
                && !is_keyword(&lw)
                && lw != "pi"
                && codes::constant_named(name).is_none()
                && !codes::function_named(name).is_some_and(codes::bare)
                && !taken(&lw);
            part("", name, "", braced, free)
        }
    }
}

/// The formula text FileMaker shows for `05` (§2.1): numbers canonical with
/// the locale's decimal separator, names through `names`, functions by
/// their English name (🔸 the French application shows French names).
///
/// A line break typed inside quotes (U+E004) stays as is, so the text
/// compiles back to the same `05`; [`shown_text`] shows it as `¶`.
pub fn source_text(toks: &[Tok], loc: &LocaleElements, names: &dyn Names) -> Result<String, Error> {
    text_of(toks, loc, names, false)
}

/// [`source_text`] as FileMaker displays it (Specify Calculation, script
/// steps, Data Viewer): a line break typed inside quotes shows as `¶`.
pub fn shown_text(toks: &[Tok], loc: &LocaleElements, names: &dyn Names) -> Result<String, Error> {
    text_of(toks, loc, names, true)
}

fn text_of(
    toks: &[Tok],
    loc: &LocaleElements,
    names: &dyn Names,
    shown: bool,
) -> Result<String, Error> {
    let mut s = String::new();
    // The names a bare field name would be read as: the formula's Let
    // names, the function's parameters and the custom functions.
    let local = |n: &str| {
        toks.iter()
            .any(|t| matches!(t, Tok::Local(l) if l.as_str().to_lowercase() == n))
            || names.parameters().iter().any(|p| p.to_lowercase() == n)
            || names.custom_function_id(n).is_some()
    };
    for t in toks {
        match t {
            Tok::Num(n) => s += &n.to_text(loc.decimal_sep),
            Tok::Text(t) => {
                s.push('"');
                for c in t.as_str().chars() {
                    match c {
                        '"' | '\\' | '¶' => {
                            s.push('\\');
                            s.push(c);
                        }
                        '\r' => s.push('¶'),
                        '\u{E004}' if shown => s.push('¶'),
                        c => s.push(c),
                    }
                }
                s.push('"');
            }
            Tok::Field { r, flag, .. } => {
                let missing = || {
                    Error::Unresolved(format!("field {} of occurrence {}", r.field, r.occurrence))
                };
                let table = match flag & QUALIFIED != 0 || r.occurrence != names.context() {
                    true => Some(names.occurrence_name(r.occurrence).ok_or_else(missing)?),
                    false => None,
                };
                let name = names.field_name(*r).ok_or_else(missing)?;
                s += &field_text(*flag, table.as_deref(), &name, loc, &local);
            }
            Tok::Var(v) | Tok::Local(v) | Tok::Space(v) => s += v.as_str(),
            Tok::Op(c) => s += codes::op(*c).ok_or(Error::Malformed("operator"))?,
            Tok::Const(c) => s += codes::constant(*c).ok_or(Error::Malformed("constant"))?,
            Tok::GetParam(c) => {
                s += codes::get_param(*c).ok_or(Error::Unsupported("Get parameter (CAL-42b)"))?
            }
            Tok::Function { code, .. } => {
                s += codes::function_name(*code).ok_or(Error::UnknownFunction(*code))?
            }
            Tok::Custom { id, .. } => {
                s += &names
                    .custom_function_name(*id)
                    .ok_or_else(|| Error::Unresolved(format!("custom function {id}")))?
            }
            Tok::LParen => s.push('('),
            Tok::RParen => s.push(')'),
            Tok::LBracket => s.push('['),
            Tok::RBracket => s.push(']'),
            Tok::Semi => s.push(';'),
            Tok::Block(c) => s += &format!("/*{}*/", c.as_str()),
            Tok::Line(c) => s += &format!("//{}", c.as_str()),
            Tok::Slot(_) | Tok::Get(_) | Tok::Missing | Tok::Word(_) | Tok::Count(_) => {
                return Err(Error::Malformed("executable-only token in 05"));
            }
        }
    }
    Ok(s)
}

/// `05` → cal01's expression: [`source_text`], parsed by cal01.
pub fn source_expr(
    toks: &[Tok],
    loc: &'static LocaleElements,
    names: &dyn Names,
) -> Result<cal01::Expr, Error> {
    let src = source_text(toks, loc, names)?;
    cal01::parse_function(&src, &names.parameters(), loc, &Resolve(names)).map_err(Error::Syntax)
}
