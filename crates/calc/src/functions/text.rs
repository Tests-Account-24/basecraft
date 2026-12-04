//! The text functions calc still answers itself. The other CAL-10a/10b
//! functions are cal01's; Length, Trim, TrimAll, Proper and SortValues
//! stay here, where cal01 differs from FileMaker oracle rows.

use super::{int, txt};
use crate::ast::Expr;
use crate::collate::{Key, Language, file_language};
use crate::error::{EvalError, code};
use crate::eval::{Evaluator, R, compare};
use crate::value::{Value, current_locale};

fn t(c: &[char]) -> R {
    Ok(Value::Text(c.iter().collect()))
}

/// Characters of text; bytes of a container.
pub fn length(_: &mut Evaluator, a: &[Value]) -> R {
    Ok(Value::int(match &a[0] {
        Value::Container(c) => c.data.len(),
        v => v.to_text().chars().count(),
    } as i64))
}

/// Substitute ( text ; search ; replace ) or with `[search ; replace]` lists,
/// flattened into pairs for cal01 (CAL-10a).
pub fn substitute(ev: &mut Evaluator, a: &[Expr]) -> R {
    let s = ev.eval(&a[0])?;
    let pairs: Vec<(&Expr, &Expr)> = if matches!(a[1], Expr::List(_)) {
        a[1..]
            .iter()
            .map(|e| match e {
                Expr::List(p) if p.len() == 2 => Ok((&p[0], &p[1])),
                _ => Err(EvalError::new(
                    code::TOO_FEW_PARAMS,
                    "Substitute lists need [search ; replace]",
                )),
            })
            .collect::<Result<_, _>>()?
    } else if a.len() == 3 {
        vec![(&a[1], &a[2])]
    } else {
        return Err(EvalError::new(
            code::TOO_FEW_PARAMS,
            "Substitute needs search and replace",
        ));
    };
    let mut vals = vec![s];
    for (from, to) in pairs {
        vals.push(ev.eval(from)?);
        vals.push(ev.eval(to)?);
    }
    super::cal01(ev, "Substitute", &vals)
}

/// Characters Trim removes: spaces of every width (no-break, en/em,
/// ideographic, zero-width), not tabs or line breaks.
fn trim_space(c: char) -> bool {
    matches!(
        c,
        ' ' | '\u{a0}' | '\u{2000}'..='\u{200b}' | '\u{202f}' | '\u{205f}' | '\u{3000}'
    )
}

pub fn trim(_: &mut Evaluator, a: &[Value]) -> R {
    Ok(Value::text(txt(a, 0).trim_matches(trim_space)))
}

/// Japanese (non-Roman) characters for TrimAll: CJK, kana (half-width
/// too), CJK punctuation and full-width forms.
fn japanese(c: char) -> bool {
    c >= '\u{2E80}'
}

/// TrimAll: trims both ends and collapses runs of spaces to one (with
/// `trimSpaces` 1, full-width spaces count and become half-width). Between
/// two Roman characters the space stays; `trimType` 3 removes every space,
/// 0 and 1 the ones next to a Japanese character, and 1 puts one between
/// Japanese and Roman text; 2 changes nothing more.
pub fn trim_all(_: &mut Evaluator, a: &[Value]) -> R {
    let full_width = int(a, 1)? != 0;
    let kind = int(a, 2)?;
    let is_space = |c: char| c == ' ' || (full_width && c == '\u{3000}');
    let mut out: Vec<char> = Vec::new();
    let mut pending = false;
    for c in txt(a, 0).chars() {
        if is_space(c) {
            pending = !out.is_empty();
            continue;
        }
        let space = match out.last() {
            None => false,
            Some(&p) => match (japanese(p), japanese(c), kind) {
                (_, _, 3) | (true, true, _) => false,
                (false, false, _) | (_, _, 2) => pending,
                _ => kind == 1,
            },
        };
        if space {
            out.push(' ');
        }
        pending = false;
        out.push(c);
    }
    t(&out)
}

fn map_chars(a: &[Value], f: impl FnMut(char) -> char) -> R {
    Ok(Value::Text(txt(a, 0).chars().map(f).collect()))
}

fn single<I: Iterator<Item = char>>(c: char, mut it: I) -> char {
    match (it.next(), it.next()) {
        (Some(x), None) => x,
        _ => c,
    }
}

/// Proper: a letter is capitalized unless it follows a letter, a digit, a
/// period, an apostrophe or a no-break space ("o'neil" -> "O'neil",
/// "foo_bar" -> "Foo_Bar").
pub fn proper(_: &mut Evaluator, a: &[Value]) -> R {
    let mut inside = false;
    map_chars(a, |c| {
        let out = if inside {
            c.to_lowercase().next().unwrap_or(c)
        } else {
            single(c, c.to_uppercase())
        };
        inside = c.is_alphanumeric() || matches!(c, '.' | '\'' | '’' | '\u{a0}');
        out
    })
}

// ---- value lists ----------------------------------------------------------------

/// Line breaks that separate values: CR, LF (so CR LF makes an empty
/// value between them) and the Unicode line and paragraph separators.
fn value_sep(c: char) -> bool {
    matches!(c, '\r' | '\n' | '\u{2028}' | '\u{2029}')
}

/// Values are separated by line breaks; one trailing break is ignored.
pub fn split_values(s: &str) -> Vec<&str> {
    if s.is_empty() {
        return vec![];
    }
    let s = s.strip_suffix(value_sep).unwrap_or(s);
    s.split(value_sep).collect()
}

/// Each value followed by a CR, as LeftValues & co. return them.
fn join_values<'a>(v: impl IntoIterator<Item = &'a str>) -> R {
    Ok(Value::Text(
        v.into_iter().map(|s| format!("{s}\r")).collect(),
    ))
}

/// Sort/compare key for SortValues; `None` when the value
/// is not of the type.
fn typed_key(s: &str, datatype: i64) -> Option<Value> {
    use crate::value::{parse_date, parse_time, parse_timestamp};
    match datatype.abs() {
        2 => crate::value::text_to_num(s).map(Value::Number),
        3 => parse_date(s).map(Value::Date),
        4 => parse_time(s).map(Value::Time),
        5 => parse_timestamp(s).map(Value::Timestamp),
        _ => Some(Value::text(s)),
    }
}

/// The language of `SortValues`' `locale` parameter
/// (REC-03c §2.7): a public name, case-insensitively; empty or absent,
/// the file's default. `None` for any other name (the result is `?`).
fn locale_language(a: &[Value]) -> Option<Language> {
    match a.get(2).map(Value::to_text).unwrap_or_default() {
        n if n.is_empty() => Some(file_language(current_locale())),
        n => Language::from_name(&n),
    }
}

/// Text by its `SortValues` key (CAL-10b §2.3), other types as values.
fn compare_keys(lang: Language, x: &Value, y: &Value) -> std::cmp::Ordering {
    match (x, y) {
        (Value::Text(a), Value::Text(b)) => Key::new(lang, a).cmp(&Key::new(lang, b)),
        _ => compare(x, y),
    }
}

/// 1 text, 2 number, 3 date, 4 time, 5 timestamp, negative for descending;
/// anything else is ascending text.
fn datatype(a: &[Value]) -> Result<i64, EvalError> {
    let dt = if a.len() > 1 && !a[1].is_empty() {
        int(a, 1)?
    } else {
        1
    };
    Ok(if (1..=5).contains(&dt.abs()) { dt } else { 1 })
}

/// SortValues: a negative type sorts descending. Values that are not of a
/// number/date/time type keep their order, after the others ascending and
/// before them descending.
pub fn sort_values(_: &mut Evaluator, a: &[Value]) -> R {
    use std::cmp::Ordering::Equal;
    let s = txt(a, 0);
    let dt = datatype(a)?;
    let Some(lang) = locale_language(a) else {
        return Ok(Value::text("?"));
    };
    let mut v: Vec<(&str, Option<Value>)> = split_values(&s)
        .into_iter()
        .map(|x| (x, typed_key(x, dt)))
        .collect();
    let desc = dt < 0;
    // Values that are not of the type keep their order. Ascending, they
    // follow the others; descending, those without any digit come first
    // and those with digits ("2" as a date) last (FileMaker 26).
    let class = |(x, k): &(&str, Option<Value>)| match (k, desc) {
        (Some(_), false) => 0,
        (None, false) => 1,
        (None, true) if crate::value::text_to_num(x).is_none() => 0,
        (Some(_), true) => 1,
        (None, true) => 2,
    };
    v.sort_by(|a, b| {
        class(a).cmp(&class(b)).then_with(|| match (&a.1, &b.1) {
            (Some(x), Some(y)) if desc => compare_keys(lang, y, x),
            (Some(x), Some(y)) => compare_keys(lang, x, y),
            _ => Equal,
        })
    });
    join_values(v.into_iter().map(|(x, _)| x))
}

// ---- Japanese width / kana -------------------------------------------------------

fn shift(c: char, from: std::ops::RangeInclusive<u32>, delta: i64) -> char {
    if from.contains(&(c as u32)) {
        char::from_u32((c as i64 + delta) as u32).unwrap_or(c)
    } else {
        c
    }
}

pub fn roman_zenkaku(_: &mut Evaluator, a: &[Value]) -> R {
    map_chars(a, |c| {
        if c == ' ' {
            '\u{3000}'
        } else {
            shift(c, 0x21..=0x7E, 0xFEE0)
        }
    })
}

pub fn roman_hankaku(_: &mut Evaluator, a: &[Value]) -> R {
    map_chars(a, |c| {
        if c == '\u{3000}' {
            ' '
        } else {
            shift(c, 0xFF01..=0xFF5E, -0xFEE0)
        }
    })
}
