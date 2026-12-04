//! Formulas are read by the clean-room parser of CAL-01 (`cal01::parse`),
//! and its tree is mapped onto [`Expr`], which calc's evaluator runs.
//!
//! Names are not checked against a file here: a field is looked up when
//! it is evaluated (an unknown one is error 102 then), so a formula can be
//! read before its file is known. Functions are cal01's, then calc's own
//! and the reference ones ([`crate::functions::exists`]), then the custom
//! functions `custom` gives with their parameter counts.

use crate::ast::{BinOp, Expr, UnOp};
use crate::error::{ParseError, code};
use crate::functions;
use crate::value::Locale;

/// The names of the file's custom functions, with their number of
/// parameters (matched without case).
pub type Custom<'a> = &'a dyn Fn(&str) -> Option<usize>;

/// The file's custom functions with their parameters and formula.
pub type Bodies<'a> = &'a dyn Fn(&str) -> Option<(Vec<String>, String)>;

/// [`parse_in`] with no custom functions, in en-US.
pub fn parse(src: &str) -> Result<Expr, ParseError> {
    parse_with(src, &|_| None)
}

/// [`parse_in`] in en-US, the syntax stored formulas are written in.
pub fn parse_with(src: &str, custom: Custom) -> Result<Expr, ParseError> {
    parse_in(src, custom, fmlocale::en_us())
}

/// A formula written in locale `loc`: its decimal separator and its list
/// separator (`,` also separates parameters in en-US, CAL-01 §2.3).
pub fn parse_in(src: &str, custom: Custom, loc: Locale) -> Result<Expr, ParseError> {
    read(src, &[], custom, loc, false)
}

/// [`parse_in`] for a formula already accepted at entry (a stored or
/// typed calculation, a custom function): parameter counts, `Get`
/// parameters and the field-parameter rules are left to the evaluator,
/// which reports the same codes, so `EvaluationError` can read them.
pub fn parse_stored(src: &str, custom: Custom, loc: Locale) -> Result<Expr, ParseError> {
    read(src, &[], custom, loc, true)
}

/// The formula of a custom function whose parameters are `params`, read
/// as [`parse_stored`].
pub fn parse_function(
    src: &str,
    params: &[String],
    custom: Custom,
    loc: Locale,
) -> Result<Expr, ParseError> {
    read(src, params, custom, loc, true)
}

fn read(
    src: &str,
    params: &[String],
    custom: Custom,
    loc: Locale,
    deferred: bool,
) -> Result<Expr, ParseError> {
    convert(tree(src, params, custom, loc, deferred)?)
}

/// cal01's tree of `src`, read as [`parse_stored`].
pub(crate) fn parse_tree(
    src: &str,
    custom: Custom,
    loc: Locale,
) -> Result<cal01::Expr, ParseError> {
    let e = tree(src, &[], custom, loc, true)?;
    if huge(&e) {
        return Err(ParseError {
            pos: 0,
            code: code::CANNOT_EVALUATE_NUMBER,
            message: message(code::CANNOT_EVALUATE_NUMBER).into(),
        });
    }
    Ok(e)
}

/// Whether `e` holds a literal beyond the number range (over 800 decimal
/// places), which cal01 reads as empty.
fn huge(e: &cal01::Expr) -> bool {
    use cal01::{Expr as C, Target};
    let defs = |d: &[(Target, C)]| {
        d.iter()
            .any(|(t, v)| huge(v) || matches!(t, Target::Var(_, Some(r)) if huge(r)))
    };
    match e {
        C::Lit(cal01::Value::Number(None)) => true,
        C::Lit(_) | C::Field { .. } | C::LetRef(_) | C::Get(_) => false,
        C::Var { rep, .. } => rep.as_deref().is_some_and(huge),
        C::Unary(_, x) => huge(x),
        C::Binary(_, a, b) => huge(a) || huge(b),
        C::Call(_, a) | C::Custom { args: a, .. } => a.iter().any(huge),
        C::Let(d, body) => defs(d) || huge(body),
        C::While {
            init,
            cond,
            logic,
            result,
        } => defs(init) || defs(logic) || huge(cond) || huge(result),
    }
}

fn tree(
    src: &str,
    params: &[String],
    custom: Custom,
    loc: Locale,
    deferred: bool,
) -> Result<cal01::Expr, ParseError> {
    let cf = |n: &str| {
        Some(cal01::CustomFunction {
            name: n.to_string(),
            params: vec![String::new(); custom(n)?],
            body: String::new(),
        })
    };
    let names = Names { cf: &cf, deferred };
    cal01::parse_function(src, params, loc, &names).map_err(|e| syntax_error(src, &e))
}

/// The fields a stored formula references, each `(table, field)` as
/// written, those of the custom functions it calls included (CAL-03,
/// `cal01::recalc::references`). `custom` gives a custom function's
/// parameters and formula. Empty when the formula does not parse.
pub fn references(src: &str, custom: Bodies) -> Vec<(Option<String>, String)> {
    let cf = |n: &str| {
        let (params, body) = custom(n)?;
        Some(cal01::CustomFunction {
            name: n.to_string(),
            params,
            body,
        })
    };
    let names = Names {
        cf: &cf,
        deferred: true,
    };
    let loc = fmlocale::en_us();
    cal01::parse(src, loc, &names).map_or_else(
        |_| Vec::new(),
        |e| {
            cal01::recalc::references(&e, loc, &names)
                .into_iter()
                .map(|r| (r.table, r.name))
                .collect()
        },
    )
}

/// What the parser asks of a file: every field exists (checked when
/// evaluated) except a name starting with a digit (`1_000`, `0.5` where
/// the decimal is `,`), error 102 as CAL-01 §2.1 gives it.
struct Names<'a> {
    cf: &'a dyn Fn(&str) -> Option<cal01::CustomFunction>,
    deferred: bool,
}

impl cal01::Context for Names<'_> {
    fn field(&self, table: Option<&str>, name: &str) -> Result<cal01::Value, u32> {
        if table.is_some() && name.is_empty() {
            // `x::`: FileMaker looks the table up first (oracle).
            Err(code::TABLE_MISSING)
        } else if name.starts_with(|c: char| c.is_ascii_digit()) {
            Err(code::FIELD_MISSING)
        } else {
            Ok(cal01::Value::empty())
        }
    }
    fn variable(&self, _name: &str, _rep: i64) -> cal01::Value {
        cal01::Value::empty()
    }
    fn set_variable(&mut self, _name: &str, _rep: i64, _value: cal01::Value) {}
    fn current_year(&self) -> i32 {
        2000
    }
    fn custom_function(&self, name: &str) -> Option<cal01::CustomFunction> {
        (self.cf)(name)
    }
    /// Related or not is known when evaluated (`Lookup`).
    fn is_related(&self, _table: &str) -> bool {
        true
    }
    fn function_override(&self, name: &str) -> Option<(&'static str, usize, usize)> {
        function_override(name)
    }
    fn extra_function(&self, name: &str) -> Option<(&'static str, usize, usize)> {
        functions::signature(name)
    }
    fn extra_get(&self, param: &str) -> Option<&'static str> {
        functions::get_parameter(param)
    }
    fn deferred_checks(&self) -> bool {
        self.deferred
    }
}

/// Functions whose parameter counts cal01 gives narrower than
/// FileMaker's (oracle and the reference signatures): calc's are kept.
pub(crate) fn function_override(name: &str) -> Option<(&'static str, usize, usize)> {
    [
        "Location",
        "LocationValues",
        "Furigana",
        "GetRecordIDsFromFoundSet",
    ]
    .iter()
    .any(|f| f.eq_ignore_ascii_case(name))
    .then(|| functions::signature(name))
    .flatten()
}

/// A [`cal01::SyntaxError`] as calc reports it: the code `Evaluate`
/// gives, at a character offset.
fn syntax_error(src: &str, e: &cal01::SyntaxError) -> ParseError {
    let code = match e.code {
        // A lone Let name or variable given to an aggregate (CAL-16 v1.2).
        cal01::MISSING_FIELD => code::FIELD_MISSING,
        cal01::UNRELATED_TABLE => code::TABLE_MISSING,
        c => c,
    };
    let pos = src.get(..e.span.start).map_or(0, |s| s.chars().count());
    ParseError {
        pos,
        code,
        message: message(code).into(),
    }
}

/// The public description of a syntax error code (CAL-01 §1).
fn message(c: u32) -> &'static str {
    match c {
        code::FIELD_MISSING => "field is missing",
        code::TABLE_MISSING => "table is missing",
        code::TOO_FEW_PARAMS => "too few parameters in the function",
        code::TOO_MANY_PARAMS => "too many parameters in the function",
        code::UNEXPECTED_END => "unexpected end of calculation",
        code::OPERAND_EXPECTED => "number, text constant, field name or \"(\" expected",
        code::UNTERMINATED_COMMENT => "comment is not terminated with \"*/\"",
        code::UNTERMINATED_TEXT => "text constant must end with a quotation mark",
        code::UNBALANCED_PAREN => "unbalanced parenthesis",
        code::OPERATOR_MISSING => "operator missing, function not found or \"(\" not expected",
        code::LIST_NOT_ALLOWED => "list usage is not allowed in this function",
        code::OPERATOR_EXPECTED => "an operator is expected here",
        code::FIELD_ALONE_NEEDED => "a field alone is needed here",
        code::BAD_GET_PARAM => "invalid Get parameter",
        code::CANNOT_EVALUATE_NUMBER => "cannot evaluate the number",
        _ => "syntax error",
    }
}

fn boxed(e: cal01::Expr) -> Result<Box<Expr>, ParseError> {
    convert(e).map(Box::new)
}

fn all(es: Vec<cal01::Expr>) -> Result<Vec<Expr>, ParseError> {
    es.into_iter().map(convert).collect()
}

fn field(name: String) -> Expr {
    Expr::Field {
        table: None,
        name,
        rep: None,
    }
}

/// `name = value` definitions of `Let` and `While`, as calc binds them.
fn definitions(defs: Vec<(cal01::Target, cal01::Expr)>) -> Result<Expr, ParseError> {
    let defs = defs
        .into_iter()
        .map(|(t, v)| {
            let target = match t {
                cal01::Target::Local(n) => field(n),
                cal01::Target::Var(name, rep) => Expr::Var {
                    name,
                    rep: rep.map(|r| boxed(*r)).transpose()?,
                },
            };
            Ok(Expr::Binary(BinOp::Eq, Box::new(target), boxed(v)?))
        })
        .collect::<Result<_, ParseError>>()?;
    Ok(Expr::List(defs))
}

/// `[a ; b]`, `[a ; b ; c]` … groups of `n` from the flattened arguments.
fn groups(mut args: Vec<Expr>, n: usize) -> Vec<Expr> {
    let rest = args.split_off(1);
    let mut chunks = rest.chunks(n).map(|c| Expr::List(c.to_vec())).collect();
    args.append(&mut chunks);
    args
}

fn call(name: &str, args: Vec<Expr>) -> Expr {
    Expr::Call {
        name: name.to_string(),
        args,
    }
}

fn convert(e: cal01::Expr) -> Result<Expr, ParseError> {
    use cal01::Expr as C;
    Ok(match e {
        C::Lit(cal01::Value::Number(Some(n))) => {
            // `Pi` is read as its literal; calc widens it in SetPrecision.
            if n == crate::num::Num::pi(&crate::num::Precision::default()) {
                call("Pi", Vec::new())
            } else {
                Expr::Number(n)
            }
        }
        // A literal beyond the number range (over 800 decimal places).
        C::Lit(cal01::Value::Number(None)) => {
            return Err(ParseError {
                pos: 0,
                code: code::CANNOT_EVALUATE_NUMBER,
                message: message(code::CANNOT_EVALUATE_NUMBER).into(),
            });
        }
        C::Lit(cal01::Value::Text(s)) => Expr::Text(s),
        C::Lit(v) => Expr::Text(v.to_text(fmlocale::en_us())),
        C::Field { table, name } => Expr::Field {
            table,
            name,
            rep: None,
        },
        C::LetRef(n) => field(n),
        C::Var { name, rep } => Expr::Var {
            name,
            rep: rep.map(|r| boxed(*r)).transpose()?,
        },
        C::Unary(op, x) => Expr::Unary(
            match op {
                cal01::UnOp::Neg => UnOp::Neg,
                cal01::UnOp::Pos => UnOp::Plus,
                cal01::UnOp::Not => UnOp::Not,
            },
            boxed(*x)?,
        ),
        C::Binary(op, l, r) => {
            use cal01::Cmp;
            let op = match op {
                cal01::BinOp::Or => BinOp::Or,
                cal01::BinOp::Xor => BinOp::Xor,
                cal01::BinOp::And => BinOp::And,
                cal01::BinOp::Concat => BinOp::Concat,
                cal01::BinOp::Add => BinOp::Add,
                cal01::BinOp::Sub => BinOp::Sub,
                cal01::BinOp::Mul => BinOp::Mul,
                cal01::BinOp::Div => BinOp::Div,
                cal01::BinOp::Pow => BinOp::Pow,
                cal01::BinOp::Cmp(c) => match c.base() {
                    Cmp::Eq => BinOp::Eq,
                    Cmp::Lt => BinOp::Lt,
                    Cmp::Gt => BinOp::Gt,
                    Cmp::Le => BinOp::Le,
                    Cmp::Ge => BinOp::Ge,
                    _ => BinOp::Ne,
                },
            };
            Expr::Binary(op, boxed(*l)?, boxed(*r)?)
        }
        // `field[n]` (CAL-42a: the same form as GetRepetition).
        C::Call("GetRepetition", mut a) if matches!(a.first(), Some(C::Field { .. })) => {
            let n = a.pop().map(boxed).transpose()?;
            match convert(a.remove(0))? {
                Expr::Field { table, name, .. } => Expr::Field {
                    table,
                    name,
                    rep: n,
                },
                e => e,
            }
        }
        // The trigger fields, one list.
        C::Call("Evaluate", a) if a.len() > 2 => {
            let mut a = all(a)?;
            let triggers = a.split_off(1);
            a.push(Expr::List(triggers));
            call("Evaluate", a)
        }
        C::Call("Substitute", a) if a.len() > 3 => call("Substitute", groups(all(a)?, 2)),
        C::Call("JSONSetElement", a) if a.len() > 4 => call("JSONSetElement", groups(all(a)?, 3)),
        C::Call(name, a) => call(name, all(a)?),
        C::Custom { name, args } => call(&name, all(args)?),
        C::Let(defs, body) => call("Let", vec![definitions(defs)?, convert(*body)?]),
        C::While {
            init,
            cond,
            logic,
            result,
        } => call(
            "While",
            vec![
                definitions(init)?,
                convert(*cond)?,
                definitions(logic)?,
                convert(*result)?,
            ],
        ),
        C::Get(p) => call("Get", vec![field(p.to_string())]),
    })
}

/// A formula typed in locale `loc` (LOC-01 §2.4.1, the active locale)
/// rewritten with `.` as the decimal of its number literals, the syntax
/// stored formulas are written and compiled in. Text that does not lex
/// comes back as it is, for the compiler to report.
// ponytail: an en-US literal such as `1.9`, a missing field in fr-FR
// (CAL-15 §2.2.3), is left as it is and so stays a number.
pub fn delocalize(src: &str, loc: Locale) -> String {
    use cal01::lex::Tok;
    let dec = loc.decimal_sep;
    let toks = cal01::lex::lex(src, dec);
    if dec == '.' || toks.iter().any(|t| matches!(t.tok, Tok::Err(_))) {
        return src.to_string();
    }
    let mut out = String::with_capacity(src.len());
    let mut at = 0;
    for t in toks.iter().filter(|t| matches!(t.tok, Tok::Num(_))) {
        out.push_str(&src[at..t.span.start]);
        out.push_str(&src[t.span.clone()].replace(dec, "."));
        at = t.span.end;
    }
    out.push_str(&src[at..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn precedence() {
        let n = |i| Box::new(Expr::Number(crate::num::int(i)));
        assert_eq!(
            parse("1+2*3").unwrap(),
            Expr::Binary(
                BinOp::Add,
                n(1),
                Box::new(Expr::Binary(BinOp::Mul, n(2), n(3)))
            )
        );
        // Prefix minus binds tighter than `^`, which is left-associative.
        assert_eq!(
            parse("-2^2").unwrap(),
            Expr::Binary(BinOp::Pow, Box::new(Expr::Unary(UnOp::Neg, n(2))), n(2))
        );
        assert_eq!(
            parse("2^3^2").unwrap(),
            Expr::Binary(
                BinOp::Pow,
                Box::new(Expr::Binary(BinOp::Pow, n(2), n(3))),
                n(2)
            )
        );
        assert_eq!(parse("1,2").unwrap_err().code, code::OPERATOR_EXPECTED);
        assert_eq!(
            parse("left(1,2)").unwrap(),
            call(
                "Left",
                vec![
                    Expr::Number(crate::num::int(1)),
                    Expr::Number(crate::num::int(2))
                ]
            )
        );
    }

    #[test]
    fn errors() {
        let e = |s: &str| parse(s).unwrap_err();
        assert_eq!(e("1 +").code, code::OPERAND_EXPECTED);
        assert_eq!(e("1 +").pos, 3);
        assert_eq!(e("(1 + 2").code, code::UNBALANCED_PAREN);
        assert_eq!(e("1 + 2)").code, code::OPERATOR_EXPECTED);
        assert_eq!(e("NoSuchFunction ( 1 )").code, code::OPERATOR_MISSING);
        assert_eq!(e("\"abc").code, code::UNTERMINATED_TEXT);
        assert_eq!(e("1 /* x").code, code::UNTERMINATED_COMMENT);
        assert_eq!(e("1 2").code, code::OPERATOR_EXPECTED);
        assert_eq!(e("1 2").pos, 2);
        assert_eq!(e("If(1;)").pos, 5);
        assert_eq!(e("1_000").code, code::FIELD_MISSING);
    }

    #[test]
    fn names() {
        let f = |t: Option<&str>, n: &str| Expr::Field {
            table: t.map(str::to_string),
            name: n.into(),
            rep: None,
        };
        assert_eq!(
            parse("${T}::${odd-field}").unwrap(),
            f(Some("T"), "odd-field")
        );
        assert_eq!(parse("T::${odd-field}").unwrap(), f(Some("T"), "odd-field"));
        assert_eq!(parse("Clé primaire").unwrap(), f(None, "Clé primaire"));
        assert_eq!(parse("${a b}").unwrap(), f(None, "a b"));
        let custom = |n: &str| n.eq_ignore_ascii_case("cf").then_some(1);
        assert!(parse_with("cf ( 1 )", &custom).is_ok());
        assert_eq!(parse("cf ( 1 )").unwrap_err().code, code::OPERATOR_MISSING);
    }

    #[test]
    fn references() {
        let custom = |n: &str| {
            n.eq_ignore_ascii_case("cf")
                .then(|| (vec!["x".to_string()], "${d} + x".to_string()))
        };
        assert_eq!(
            super::references(
                "${a} & T::b & Evaluate ( \"c\" ) & cf ( 1 ) & Let ( e = 1 ; e )",
                &custom
            ),
            vec![
                (None, "a".into()),
                (Some("T".into()), "b".into()),
                (None, "d".into())
            ]
        );
        assert!(super::references("1 +", &custom).is_empty());
    }

    #[test]
    fn delocalize() {
        let fr = fmlocale::fr_fr();
        assert_eq!(
            super::delocalize("Round ( 1,5 ; 0 ) & \"1,5\" & ,25 + 2", fr),
            "Round ( 1.5 ; 0 ) & \"1,5\" & .25 + 2"
        );
        assert_eq!(super::delocalize("1,5", fmlocale::en_us()), "1,5");
        assert_eq!(super::delocalize("\"open", fr), "\"open");
    }
}
