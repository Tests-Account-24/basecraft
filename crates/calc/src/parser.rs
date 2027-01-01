//! Formulas are read by the clean-room parser of CAL-01 (`cal01::parse`)
//! into cal01's tree, which cal01's evaluator runs ([`crate::bridge`]).
//!
//! Names are not checked against a file here: a field is looked up when
//! it is evaluated (an unknown one is error 102 then), so a formula can be
//! read before its file is known. Functions are cal01's, then calc's own
//! and the reference ones ([`crate::functions::exists`]), then the custom
//! functions `custom` gives with their parameter counts.

use crate::error::{ParseError, code};
use crate::functions;
use crate::value::Locale;
use cal01::Expr;
/// The formula lexer, for the interface's own reading of a formula.
pub use cal01::lex;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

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

/// One [`parse_stored`]: the custom function lookups it made, with their
/// answers, and its result.
struct Parsed {
    lookups: Vec<(String, Option<usize>)>,
    result: Result<Rc<Expr>, ParseError>,
}

/// Parses kept per thread, by formula text, then by locale.
type Cache = HashMap<String, Vec<(usize, Rc<Parsed>)>>;

thread_local! {
    static CACHE: RefCell<Cache> = RefCell::new(HashMap::new());
}

/// Formulas the cache holds before it starts over.
// ponytail: dropped whole when full, an LRU if a file ever evaluates more
// distinct formulas than this in a loop.
const CACHE_SIZE: usize = 4096;

/// [`parse_stored`], each formula parsed once per thread and locale. A
/// parse is reused while `custom` still answers each name it asked about
/// as it did then, so a custom function added, removed or given another
/// parameter count is read again; an edited formula is another text.
pub fn parse_stored_cached(src: &str, custom: Custom, loc: Locale) -> Result<Rc<Expr>, ParseError> {
    let key = std::ptr::from_ref(loc) as usize;
    let hit = CACHE.with(|c| {
        let c = c.borrow();
        let (_, p) = c.get(src)?.iter().find(|(l, _)| *l == key)?;
        Some(p.clone())
    });
    if let Some(p) = hit
        && p.lookups.iter().all(|(n, count)| custom(n) == *count)
    {
        return p.result.clone();
    }
    let lookups = RefCell::new(Vec::new());
    let seen = |n: &str| {
        let count = custom(n);
        lookups.borrow_mut().push((n.to_string(), count));
        count
    };
    let result = parse_stored(src, &seen, loc).map(Rc::new);
    let parsed = Rc::new(Parsed {
        lookups: lookups.into_inner(),
        result: result.clone(),
    });
    CACHE.with(|c| {
        let mut c = c.borrow_mut();
        if c.len() >= CACHE_SIZE {
            c.clear();
        }
        let e = c.entry(src.to_string()).or_default();
        e.retain(|(l, _)| *l != key);
        e.push((key, parsed));
    });
    result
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
    let e = tree(src, params, custom, loc, deferred)?;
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
    let refs = walked(src, custom, cal01::recalc::references).unwrap_or_default();
    refs.into_iter().map(|r| (r.table, r.name)).collect()
}

/// Whether a stored formula, or a custom function it calls, uses `Self`
/// (not in a comment or a text).
pub fn reads_self(src: &str, custom: Bodies) -> bool {
    walked(src, custom, cal01::recalc::reads_self).unwrap_or(false)
}

/// Whether a function of a stored formula may read a field in other
/// repetitions or records than a plain reference (see
/// [`cal01::recalc::reads_elsewhere`]).
pub fn reads_elsewhere(src: &str, custom: Bodies) -> bool {
    walked(src, custom, cal01::recalc::reads_elsewhere).unwrap_or(false)
}

/// What `walk` finds in a stored formula; `None` when it does not parse.
fn walked<T>(
    src: &str,
    custom: Bodies,
    walk: fn(&Expr, Locale, &dyn cal01::Context) -> T,
) -> Option<T> {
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
    let e = cal01::parse(src, loc, &names).ok()?;
    Some(walk(&e, loc, &names))
}

/// [`references`] of a formula whose result depends on nothing else: only
/// operators, and functions that read neither the clock, a variable, a
/// window nor other records of the found set. `None` for any other, and
/// for one that calls a custom function or does not parse.
pub fn steady_references(src: &str) -> Option<Vec<(Option<String>, String)>> {
    use cal01::{Expr, Target};
    const STEADY: [&str; 46] = [
        "Abs",
        "Average",
        "Case",
        "Ceiling",
        "Choose",
        "Count",
        "Date",
        "Day",
        "DayOfWeek",
        "DayOfYear",
        "Exact",
        "Filter",
        "FilterValues",
        "Floor",
        "GetAsNumber",
        "GetAsText",
        "GetAsTime",
        "GetValue",
        "Hour",
        "If",
        "Int",
        "IsEmpty",
        "Left",
        "LeftWords",
        "Length",
        "List",
        "Lower",
        "Max",
        "Middle",
        "MiddleWords",
        "Min",
        "Minute",
        "Mod",
        "Month",
        "PatternCount",
        "Position",
        "Proper",
        "Right",
        "RightWords",
        "Round",
        "Substitute",
        "Sum",
        "Trim",
        "Truncate",
        "Upper",
        "Year",
    ];
    fn defs(d: &[(Target, Expr)]) -> bool {
        d.iter()
            .all(|(t, e)| matches!(t, Target::Local(_)) && steady(e))
    }
    fn steady(e: &Expr) -> bool {
        match e {
            Expr::Lit(_) | Expr::LetRef(_) | Expr::Field { .. } => true,
            Expr::Unary(_, a) => steady(a),
            Expr::Binary(_, a, b) => steady(a) && steady(b),
            Expr::Call(name, args) => STEADY.contains(name) && args.iter().all(steady),
            Expr::Let(d, body) => defs(d) && steady(body),
            _ => false,
        }
    }
    let names = Names {
        cf: &|_| None,
        deferred: true,
    };
    let loc = fmlocale::en_us();
    let e = cal01::parse(src, loc, &names).ok().filter(steady)?;
    let refs = cal01::recalc::references(&e, loc, &names).into_iter();
    Some(refs.map(|r| (r.table, r.name)).collect())
}

/// What the parser asks of a file: every field exists (checked when
/// evaluated) except a name starting with a digit (`1_000`, `0.5` where
/// the decimal is `,`), error 102 as CAL-01 §2.1 gives it.
struct Names<'a> {
    cf: &'a dyn Fn(&str) -> Option<cal01::CustomFunction>,
    deferred: bool,
}

impl cal01::Context for Names<'_> {
    fn field(&self, _table: Option<&str>, name: &str) -> Result<cal01::Value, u32> {
        if name.starts_with(|c: char| c.is_ascii_digit()) {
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

/// A [`cal01::SyntaxError`] as calc reports it: the code `Evaluate`
/// gives, at a character offset.
fn syntax_error(src: &str, e: &cal01::SyntaxError) -> ParseError {
    let code = match e.code {
        // A lone variable given to an aggregate (CAL-16 v1.2).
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

/// A formula typed in locale `loc` (LOC-01 §2.4.1, the active locale)
/// rewritten with `.` as the decimal of its number literals, the syntax
/// stored formulas are written and compiled in. An unfinished literal
/// (`5,`) becomes an unfinished one (`5.`), for the compiler to refuse.
// ponytail: an en-US literal such as `1.9`, a missing field in fr-FR
// (CAL-15 §2.2.3), is left as it is and so stays a number: `typed` refuses
// it, for the callers whose stored formulas are shown with `localize`.
pub fn delocalize(src: &str, loc: Locale) -> String {
    decimals(src, loc.decimal_sep, '.')
}

/// A stored formula (en-US syntax) as it is shown for typing in locale
/// `loc`: the reverse of [`delocalize`] (CAL-42a §2.1: `0,1` shows `,1`).
pub fn localize(src: &str, loc: Locale) -> String {
    decimals(src, '.', loc.decimal_sep)
}

/// `src`, read with the decimal separator `from`, with `to` in its number
/// literals.
fn decimals(src: &str, from: char, to: char) -> String {
    use cal01::lex::Tok;
    if from == to {
        return src.to_string();
    }
    let mut out = String::with_capacity(src.len());
    let mut at = 0;
    for t in cal01::lex::lex(src, from) {
        if matches!(t.tok, Tok::Num(_) | Tok::Err(code::CANNOT_EVALUATE_NUMBER)) {
            out.push_str(&src[at..t.span.start]);
            out.push_str(&src[t.span.clone()].replace(from, &to.to_string()));
            at = t.span.end;
        }
    }
    out.push_str(&src[at..]);
    out
}

/// [`delocalize`] for a formula typed in locale `loc`, or the error
/// FileMaker refuses there what en-US would accept (LOC-01 §2.4.1): in
/// fr-FR, `1.5` is an unknown name and `,` separates no parameters. The
/// compiler finds any other error.
pub fn typed(src: &str, loc: Locale) -> Result<String, cal01::SyntaxError> {
    use lex::{Tok, lex};
    // A name that en-US reads as a number: `.5`, and the end of `1.5`.
    let number = |w: &str| {
        w.strip_prefix('.')
            .is_some_and(|r| r.starts_with(|c: char| c.is_ascii_digit()))
    };
    let wrong = lex(src, loc.decimal_sep).into_iter().find_map(|t| {
        // (Where `.` is the decimal, no name starts so.)
        let code = match &t.tok {
            Tok::Word(_) | Tok::Glued(_) if number(&src[t.span.clone()]) => code::FIELD_MISSING,
            Tok::Comma if loc.list_sep != ',' => code::OPERATOR_EXPECTED,
            _ => return None,
        };
        Some(cal01::SyntaxError { code, span: t.span })
    });
    wrong.map_or_else(|| Ok(delocalize(src, loc)), Err)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn precedence() {
        use cal01::{BinOp, UnOp};
        let n = |i| Box::new(Expr::Lit(cal01::Value::number(crate::num::int(i))));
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
            Expr::Call("Left", vec![*n(1), *n(2)])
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
        // One unfinished literal leaves the others numbers, and is refused
        // where it is (CAL-01 §2.5): not `Max ( 1 ; 5 ; 1 ; 2 )`.
        let s = super::delocalize("Max ( 1,5 ; 1, 2 )", fr);
        assert_eq!(s, "Max ( 1.5 ; 1. 2 )");
        let e = parse(&s).unwrap_err();
        assert_eq!((e.code, e.pos), (code::CANNOT_EVALUATE_NUMBER, 12));
        // Shown again as typed.
        let s = "Round ( ,5 ; 1,0E+20 ) & \"1.5\" & T::a.5";
        assert_eq!(super::localize(&super::delocalize(s, fr), fr), s);
    }

    /// LOC-01 §2.4.1, CAL-01 §3.6: what fr-FR refuses at entry, and where.
    #[test]
    fn typed() {
        let fr = fmlocale::fr_fr();
        let t = |s: &str| super::typed(s, fr).map_err(|e| (e.code, e.span.start));
        assert_eq!(t("1,5 + cf ( ,5 )").unwrap(), "1.5 + cf ( .5 )");
        for s in [
            "Date ( 1 ; 2 ; 2019 )",
            "1er & T::${a.5} & ${.5} & a.5 & ${x.y}::.5",
            "\"1.5, 2\" & 1 // 1.5, 2",
        ] {
            assert_eq!(t(s).unwrap(), s);
        }
        assert_eq!(t("0.5"), Err((code::FIELD_MISSING, 1)));
        assert_eq!(t(".5"), Err((code::FIELD_MISSING, 0)));
        assert_eq!(t("1.2.3"), Err((code::FIELD_MISSING, 1)));
        assert_eq!(
            t("Date ( 1 , 2 , 2019 )"),
            Err((code::OPERATOR_EXPECTED, 9))
        );
        let s = "Max ( 1.5 , 2 )";
        assert_eq!(super::typed(s, fmlocale::en_us()).unwrap(), s);
    }
}
