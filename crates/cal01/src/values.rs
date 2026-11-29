//! CAL-10b over plain strings: value lists (§2.1–2.2), words (§2.5),
//! `Filter` (§2.6) and `Quote` (§2.7). `SortValues` and `UniqueValues`
//! convert values, so they live in the evaluator, with [`crate::collate`].

use crate::text::{bounds, is_mark, lower_char};

// ------------------------------------------------------------------ values

fn separator(c: char) -> bool {
    matches!(c, '\r' | '\n' | '\u{2028}' | '\u{2029}')
}

/// The values of a list: cut at every separator (CR LF is two), a single
/// separator at the very end starting no value.
pub fn split(s: &str) -> Vec<&str> {
    if s.is_empty() {
        return Vec::new();
    }
    let mut v: Vec<&str> = s.split(separator).collect();
    if s.ends_with(separator) {
        v.pop();
    }
    v
}

/// Each value followed by a CR.
pub fn join<'a>(vals: impl IntoIterator<Item = &'a str>) -> String {
    vals.into_iter()
        .fold(String::new(), |acc, v| acc + v + "\r")
}

/// `n` as a count of at most `max`.
fn clamp(n: i64, max: usize) -> usize {
    usize::try_from(n.max(0)).unwrap_or(usize::MAX).min(max)
}

/// The 0-based range of `n` items from the 1-based `start` (a start below
/// 1 is 1, the count kept), as `Middle` does (CAL-10a §2.3).
fn middle_range(len: usize, start: i64, n: i64) -> std::ops::Range<usize> {
    let st = clamp(start.max(1), usize::MAX);
    if n <= 0 || st > len {
        return 0..0;
    }
    st - 1..(st - 1).saturating_add(clamp(n, len)).min(len)
}

pub fn get_value(s: &str, n: i64) -> &str {
    let v = split(s);
    match usize::try_from(n) {
        Ok(i) if i >= 1 && i <= v.len() => v[i - 1],
        _ => "",
    }
}

pub fn left_values(s: &str, n: i64) -> String {
    let v = split(s);
    join(v[..clamp(n, v.len())].iter().copied())
}

pub fn right_values(s: &str, n: i64) -> String {
    let v = split(s);
    join(v[v.len() - clamp(n, v.len())..].iter().copied())
}

pub fn middle_values(s: &str, start: i64, n: i64) -> String {
    let v = split(s);
    join(v[middle_range(v.len(), start, n)].iter().copied())
}

/// `FilterValues` (§2.2): simple lowercase, no accent folding, no
/// normalisation, whole values.
pub fn filter_values(s: &str, filter: &str) -> String {
    let fold = |v: &str| v.chars().map(lower_char).collect::<String>();
    let keep: Vec<String> = split(filter).into_iter().map(fold).collect();
    join(split(s).into_iter().filter(|v| keep.contains(&fold(v))))
}

// ------------------------------------------------------------------- words

#[derive(Clone, Copy, PartialEq)]
enum Class {
    Letter,
    Digit,
    Han,
    Hiragana,
    Katakana,
    Emoji,
}

fn class(c: char) -> Option<Class> {
    Some(match c as u32 {
        // 🔸 emoji: the pictographic blocks, with the zero-width joiner.
        0x1F000..=0x1FAFF | 0x2600..=0x27BF | 0x2300..=0x23FF | 0x2B00..=0x2BFF | 0x200D => {
            Class::Emoji
        }
        0x3040..=0x309F => Class::Hiragana,
        0x30A0..=0x30FF | 0x31F0..=0x31FF | 0xFF66..=0xFF9F => Class::Katakana,
        0x3005 | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF | 0x20000..=0x3134F => {
            Class::Han
        }
        _ if c.is_numeric() => Class::Digit,
        _ if c.is_alphabetic() || is_mark(c) => Class::Letter,
        _ => return None,
    })
}

/// Letters and digits form one script; each other class is its own.
fn script(c: Class) -> Class {
    if c == Class::Digit { Class::Letter } else { c }
}

/// Whether `j` between `a` and `b` joins them (§2.5 *Joiners*). `fr`: the
/// fr-FR rules (apostrophe and digit `.` separate).
fn joiner(a: Class, j: char, b: Class, fr: bool) -> bool {
    use Class::{Digit, Letter};
    match (j, a, b) {
        ('.', Letter, Letter) => true,
        ('.', Digit, Digit) => !fr,
        ('\'' | '\u{2019}', Letter, Letter) => !fr,
        (',' | ':' | '/' | '-', Digit, Digit) => true,
        _ => false,
    }
}

/// The byte span of each word.
pub fn words(s: &str, fr: bool) -> Vec<(usize, usize)> {
    let b = bounds(s);
    let els: Vec<(usize, usize, char)> = b
        .windows(2)
        .map(|w| (w[0], w[1], s[w[0]..].chars().next().unwrap_or(' ')))
        .collect();
    let mut out: Vec<(usize, usize)> = Vec::new();
    // The class of the last element of the current word.
    let mut last: Option<Class> = None;
    let mut i = 0;
    while i < els.len() {
        let (st, en, c) = els[i];
        let Some(k) = class(c) else {
            // A joiner between the current word and a word character.
            if let (Some(a), Some(&(_, en2, c2))) = (last, els.get(i + 1))
                && let Some(b) = class(c2)
                && script(a) == Class::Letter
                && script(b) == Class::Letter
                && joiner(a, c, b, fr)
                && let Some(w) = out.last_mut()
            {
                w.1 = en2;
                last = Some(b);
                i += 2;
                continue;
            }
            last = None;
            i += 1;
            continue;
        };
        match (last, out.last_mut()) {
            (Some(a), Some(w)) if script(a) == script(k) => w.1 = en,
            _ => out.push((st, en)),
        }
        last = Some(k);
        i += 1;
    }
    out
}

pub fn left_words(s: &str, n: i64, fr: bool) -> &str {
    let w = words(s, fr);
    let n = clamp(n, w.len());
    if n == 0 { "" } else { &s[w[0].0..w[n - 1].1] }
}

pub fn right_words(s: &str, n: i64, fr: bool) -> &str {
    let w = words(s, fr);
    let n = clamp(n, w.len());
    if n == 0 {
        ""
    } else {
        &s[w[w.len() - n].0..w[w.len() - 1].1]
    }
}

pub fn middle_words(s: &str, start: i64, n: i64, fr: bool) -> &str {
    let w = words(s, fr);
    let r = middle_range(w.len(), start, n);
    if r.is_empty() {
        ""
    } else {
        &s[w[r.start].0..w[r.end - 1].1]
    }
}

// ------------------------------------------------------------------- other

/// `Filter` (§2.6): the text elements of `s` found among those of `keep`,
/// exactly.
pub fn filter(s: &str, keep: &str) -> String {
    let els =
        |t: &str| -> Vec<(usize, usize)> { bounds(t).windows(2).map(|w| (w[0], w[1])).collect() };
    let k: Vec<&str> = els(keep).into_iter().map(|(a, b)| &keep[a..b]).collect();
    els(s)
        .into_iter()
        .map(|(a, b)| &s[a..b])
        .filter(|e| k.contains(e))
        .collect()
}

/// `Quote` (§2.7). A `\` is doubled where the literal would otherwise read
/// it as an escape or as escaping the closing quote: before `"`, `\`, `¶`
/// (either a CR or the pilcrow, both written `¶`) and at the end. Before any
/// other character it stays single, as the literal keeps it (CAL-01: `"a\b"`
/// = `a\b`; QU04 and QU11 give `Quote("a\b")` = `"a\b"`).
pub fn quote(s: &str) -> String {
    let cs: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for (i, &c) in cs.iter().enumerate() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' if matches!(cs.get(i + 1), None | Some('"' | '\\' | '\r' | '¶')) => {
                out.push_str("\\\\")
            }
            '\r' => out.push('¶'),
            '¶' => out.push_str("\\¶"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_and_words() {
        assert_eq!(split("a\r\nb"), ["a", "", "b"]);
        assert_eq!(split("\r").len(), 1);
        assert_eq!(split("a\rb\r\r").len(), 3);
        let n = |s, fr| words(s, fr).len();
        assert_eq!((n("l'été est là", true), n("l'été est là", false)), (4, 3));
        assert_eq!((n("3.14", true), n("3.14", false)), (2, 1));
        assert_eq!(n("e-mail@x.com", true), 3);
        assert_eq!(n("日本語のテキスト", true), 3);
        assert_eq!(n("1/2/x", true), 2);
        assert_eq!(left_words("(a) b", 1, true), "a");
        assert_eq!(quote("a\\b\\"), "\"a\\b\\\\\"");
    }
}
