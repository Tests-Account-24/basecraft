//! CAL-10a text functions over plain strings: text elements (§2.1), case
//! (§2.4–2.5), search and replace (§2.7–2.9), spaces (§2.10), code units
//! (§2.11), `SerialIncrement` (§2.13) and `GetAsURLEncoded` (§2.14).
//!
//! A Rust string cannot hold a lone UTF-16 surrogate (`Char(55357)`, §2.11),
//! so one is carried as the character `LONE + (unit − 0xD800)`, and two of
//! them that meet in a concatenation become the real character ([`join`]).
// ponytail: those sentinels collide with real U+10F800–U+10FFFF text
// (plane-16 private use); a UTF-16 string type removes them.

use cal02::Decimal;
use fmcollate::words::is_mark;

const LONE: u32 = 0x10_F800;

/// A lone surrogate as its sentinel character.
fn lone(unit: u16) -> char {
    char::from_u32(LONE + u32::from(unit) - 0xD800).unwrap_or('\u{FFFD}')
}

/// The surrogate a sentinel stands for.
pub fn lone_unit(c: char) -> Option<u16> {
    let u = c as u32;
    (LONE..=LONE + 0x7FF)
        .contains(&u)
        .then(|| (u - LONE + 0xD800) as u16)
}

/// The UTF-16 code units of a text, sentinels back to their surrogate.
pub fn units(s: &str) -> Vec<u16> {
    let mut out = Vec::with_capacity(s.len());
    let mut buf = [0u16; 2];
    for c in s.chars() {
        match lone_unit(c) {
            Some(u) => out.push(u),
            None => out.extend_from_slice(c.encode_utf16(&mut buf)),
        }
    }
    out
}

/// Code units → text, a lone surrogate as its sentinel.
pub fn from_units(units: &[u16]) -> String {
    char::decode_utf16(units.iter().copied())
        .map(|r| r.unwrap_or_else(|e| lone(e.unpaired_surrogate())))
        .collect()
}

/// `a & b`: a lone high surrogate at the end of `a` and a lone low one at
/// the start of `b` make one character (`Char(55357) & Char(56832)` = 😀).
pub fn join(mut a: String, b: &str) -> String {
    let hi = a.chars().next_back().and_then(lone_unit);
    let lo = b.chars().next().and_then(lone_unit);
    if let (Some(h), Some(l)) = (hi, lo)
        && (0xD800..0xDC00).contains(&h)
        && (0xDC00..0xE000).contains(&l)
    {
        a.pop();
        a.push_str(&from_units(&[h, l]));
        let first = b.chars().next().map_or(0, char::len_utf8);
        a.push_str(&b[first..]);
        return a;
    }
    a + b
}

// ---------------------------------------------------------------- elements

#[derive(Clone, Copy, PartialEq)]
enum Jamo {
    L,
    V,
    T,
    Lv,
    Lvt,
    No,
}

fn jamo(c: char) -> Jamo {
    match c as u32 {
        0x1100..=0x115F | 0xA960..=0xA97C => Jamo::L,
        0x1160..=0x11A7 | 0xD7B0..=0xD7C6 => Jamo::V,
        0x11A8..=0x11FF | 0xD7CB..=0xD7FB => Jamo::T,
        u @ 0xAC00..=0xD7A3 if (u - 0xAC00) % 28 == 0 => Jamo::Lv,
        0xAC00..=0xD7A3 => Jamo::Lvt,
        _ => Jamo::No,
    }
}

fn devanagari_consonant(c: char) -> bool {
    matches!(c as u32, 0x0915..=0x0939 | 0x0958..=0x095F)
}

/// Whether `c` continues the element that ends with `prev` (§2.1).
fn joins(prev2: Option<char>, prev: char, c: char) -> bool {
    use Jamo::*;
    if prev == '\r' {
        return c == '\n';
    }
    if prev == '\n' {
        return false;
    }
    if is_mark(c) {
        return true;
    }
    // क्ष: consonant + virama + consonant (🔸 other Indic scripts).
    if prev == '\u{094D}' && prev2.is_some_and(devanagari_consonant) && devanagari_consonant(c) {
        return true;
    }
    matches!(
        (jamo(prev), jamo(c)),
        (L, L | V | Lv | Lvt) | (Lv | V, V | T) | (Lvt | T, T)
    )
}

/// Byte offsets of each element start, then `s.len()`.
pub fn bounds(s: &str) -> Vec<usize> {
    let mut out = Vec::new();
    let (mut p2, mut p) = (None, None);
    for (i, c) in s.char_indices() {
        if !p.is_some_and(|p| joins(p2, p, c)) {
            out.push(i);
        }
        (p2, p) = (p, Some(c));
    }
    out.push(s.len());
    out
}

/// The number of elements.
pub fn length(s: &str) -> usize {
    let (mut p2, mut p, mut n) = (None, None, 0);
    for c in s.chars() {
        if !p.is_some_and(|p| joins(p2, p, c)) {
            n += 1;
        }
        (p2, p) = (p, Some(c));
    }
    n
}

pub fn left(s: &str, n: i64) -> &str {
    if n <= 0 {
        return "";
    }
    let b = bounds(s);
    &s[..b[clamp(n, b.len() - 1)]]
}

pub fn right(s: &str, n: i64) -> &str {
    if n <= 0 {
        return "";
    }
    let b = bounds(s);
    let len = b.len() - 1;
    &s[b[len - clamp(n, len)]..]
}

/// `Middle`: a start below 1 is 1, the count unchanged (§2.3).
pub fn middle(s: &str, start: i64, n: i64) -> &str {
    let b = bounds(s);
    let len = b.len() - 1;
    let st = clamp(start.max(1), usize::MAX);
    if n <= 0 || st > len {
        return "";
    }
    &s[b[st - 1]..b[(st - 1).saturating_add(clamp(n, len)).min(len)]]
}

/// `n` as a count of at most `max`.
fn clamp(n: i64, max: usize) -> usize {
    usize::try_from(n.max(0)).unwrap_or(usize::MAX).min(max)
}

pub fn replace(s: &str, start: i64, n: i64, with: &str) -> String {
    let b = bounds(s);
    let len = b.len() - 1;
    let st = clamp(start.max(1), usize::MAX);
    if st > len {
        return join(s.to_string(), with);
    }
    let end = (st - 1).saturating_add(clamp(n, len)).min(len);
    join(join(s[..b[st - 1]].to_string(), with), &s[b[end]..])
}

/// `Substitute` of one pair; an empty search changes nothing.
pub fn substitute(s: String, search: &str, with: &str) -> String {
    if search.is_empty() {
        return s;
    }
    let out = s.replace(search, with);
    // Two halves that now meet are one character, as in [`join`].
    if out.chars().any(|c| lone_unit(c).is_some()) {
        return from_units(&units(&out));
    }
    out
}

// -------------------------------------------------------------------- case

fn single(mut it: impl Iterator<Item = char>) -> Option<char> {
    let a = it.next()?;
    it.next().is_none().then_some(a)
}

/// Simple lowercase mapping.
pub fn lower_char(c: char) -> char {
    if c == '\u{130}' {
        return 'i'; // std gives the full mapping `i̇`
    }
    single(c.to_lowercase()).unwrap_or(c)
}

/// Simple uppercase mapping: where std gives several characters, the
/// simple mapping is either none (`ß`, `ﬁ`, `ŉ`) or, for the Greek letters
/// with iota subscript, the titlecase form.
pub fn upper_char(c: char) -> char {
    let u = c as u32;
    let iota = match u {
        0x1F80..=0x1F87 | 0x1F90..=0x1F97 | 0x1FA0..=0x1FA7 => Some(u + 8),
        0x1FB3 | 0x1FC3 | 0x1FF3 => Some(u + 9),
        _ => None,
    };
    iota.and_then(char::from_u32)
        .or_else(|| single(c.to_uppercase()))
        .unwrap_or(c)
}

pub fn upper(s: &str) -> String {
    s.chars().map(upper_char).collect()
}

/// Whether the first character of `it` that is not a mark is a letter.
fn letter_first<'a>(mut it: impl Iterator<Item = &'a char>) -> bool {
    it.find(|c| !is_mark(**c))
        .is_some_and(|c| c.is_alphabetic())
}

/// `Lower`, with the final sigma: `Σ` after a letter and not before one,
/// their marks aside.
pub fn lower(s: &str) -> String {
    let cs: Vec<char> = s.chars().collect();
    (0..cs.len())
        .map(|i| match cs[i] {
            'Σ' if letter_first(cs[..i].iter().rev()) && !letter_first(cs[i + 1..].iter()) => 'ς',
            c => lower_char(c),
        })
        .collect()
}

/// CJK ideographs and kana (🔸 kana as Proper separators is unobserved).
fn non_roman(c: char) -> bool {
    matches!(c as u32,
        0x3040..=0x30FF | 0x31F0..=0x31FF | 0x3400..=0x4DBF | 0x4E00..=0x9FFF
        | 0xF900..=0xFAFF | 0xFF66..=0xFF9F | 0x20000..=0x3134F)
}

/// `Proper` (§2.5). `apostrophe`: `'` and `’` join words (en-US).
pub fn proper(s: &str, apostrophe: bool) -> String {
    let b = bounds(s);
    let els: Vec<&str> = b.windows(2).map(|w| &s[w[0]..w[1]]).collect();
    let base: Vec<char> = els
        .iter()
        .map(|e| e.chars().next().unwrap_or(' '))
        .collect();
    // The no-break space is not a separator (v1.1 §2.15, IC01).
    let word = |c: char| (c.is_alphabetic() && !non_roman(c)) || c.is_numeric() || c == '\u{A0}';
    let joiner = |c: char| c == '.' || (apostrophe && (c == '\'' || c == '\u{2019}'));
    let is_word: Vec<bool> = (0..base.len())
        .map(|i| {
            word(base[i])
                || (joiner(base[i])
                    && i > 0
                    && word(base[i - 1])
                    && base.get(i + 1).is_some_and(|&c| word(c)))
        })
        .collect();
    let mut out = String::with_capacity(s.len());
    // « Every letter is lowercased, as in Lower »: one character for one.
    let lowered = lower(s);
    let mut low = lowered.chars();
    for (i, e) in els.iter().enumerate() {
        let starts = base[i].is_alphabetic() && (i == 0 || !is_word[i - 1]);
        for (c, l) in e.chars().zip(&mut low) {
            out.push(if starts { upper_char(c) } else { l });
        }
    }
    out
}

// ------------------------------------------------------------------ search

/// Folded characters, with the element index of each.
fn folded(s: &str) -> (Vec<char>, Vec<usize>) {
    let b = bounds(s);
    let mut cs = Vec::new();
    let mut el = Vec::new();
    for (e, w) in b.windows(2).enumerate() {
        for c in s[w[0]..w[1]].chars() {
            cs.push(lower_char(c));
            el.push(e);
        }
    }
    (cs, el)
}

pub fn pattern_count(s: &str, search: &str) -> i64 {
    let h: Vec<char> = s.chars().map(lower_char).collect();
    let n: Vec<char> = search.chars().map(lower_char).collect();
    if n.is_empty() {
        return 0;
    }
    let (mut i, mut k) = (0, 0);
    while i + n.len() <= h.len() {
        if h[i..i + n.len()] == n[..] {
            k += 1;
            i += n.len();
        } else {
            i += 1;
        }
    }
    k
}

/// `Position` (§2.7): the element of the `occ`-th non-overlapping match.
pub fn position(s: &str, search: &str, start: i64, occ: i64) -> i64 {
    let (h, el) = folded(s);
    let n: Vec<char> = search.chars().map(lower_char).collect();
    let m = n.len();
    if occ == 0 || m == 0 || h.len() < m {
        return 0;
    }
    let len = el.last().map_or(0, |e| e + 1) as i64;
    let at = |i: usize| h[i..i + m] == n[..];
    let found = |i: usize| el[i] as i64 + 1;
    let mut k = 0;
    if occ > 0 {
        let st = start.max(1);
        if st > len {
            return 0;
        }
        let Some(mut i) = el.iter().position(|&e| e as i64 == st - 1) else {
            return 0;
        };
        while i + m <= h.len() {
            if at(i) {
                k += 1;
                if k == occ {
                    return found(i);
                }
                i += m;
            } else {
                i += 1;
            }
        }
    } else {
        let st = start.min(len);
        if st < 1 {
            return 0;
        }
        let last = el.iter().rposition(|&e| e as i64 == st - 1).unwrap_or(0);
        let mut i = last.min(h.len() - m) as isize;
        while i >= 0 {
            if at(i as usize) {
                k += 1;
                if k == -occ {
                    return found(i as usize);
                }
                i -= m as isize; // the next match ends before this one
            } else {
                i -= 1;
            }
        }
    }
    0
}

// ------------------------------------------------------------------ spaces

/// `Trim` (§2.10; v1.2 §2.15): U+0020, U+00A0, U+2000–U+200B, U+205F and
/// U+3000 at both ends, not U+202F (IC02, IC03, IC09).
pub fn trim(s: &str) -> &str {
    s.trim_matches(|c| {
        matches!(
            c,
            ' ' | '\u{A0}' | '\u{2000}'..='\u{200B}' | '\u{205F}' | '\u{3000}'
        )
    })
}

#[derive(PartialEq)]
enum Script {
    Roman,
    NonRoman,
    Other,
}

/// Roman: Latin letters, digits and `.` (v1.2 §2.15, IC08; 🔸 other
/// alphabets and punctuation).
/// Non-Roman also: the ideographic comma `、` and full-width Latin
/// letters (v1.1 §2.15, IC04, IC05).
fn script(c: char) -> Script {
    let latin = c.is_alphabetic() && matches!(c as u32, 0xC0..=0x24F | 0x1E00..=0x1EFF);
    if c.is_ascii_alphanumeric() || latin || c == '.' {
        Script::Roman
    } else if non_roman(c) || matches!(c, '\u{3001}' | 'Ａ'..='Ｚ' | 'ａ'..='ｚ') {
        Script::NonRoman
    } else {
        Script::Other
    }
}

/// `TrimAll` (§2.10). `full_width` 1 turns U+3000 into spaces; any other
/// value acts as 0 (🔸 only 0, 1 and 2 observed).
pub fn trim_all(s: &str, full_width: i64, kind: i64) -> String {
    let s = if full_width == 1 {
        s.replace('\u{3000}', " ")
    } else {
        s.to_string()
    };
    let kind = if (1..=3).contains(&kind) { kind } else { 0 };
    if kind == 3 {
        return s.replace(' ', "");
    }
    let cs: Vec<char> = s.chars().collect();
    let mixed = |a: char, b: char| {
        let (a, b) = (script(a), script(b));
        (a == Script::Roman && b == Script::NonRoman)
            || (a == Script::NonRoman && b == Script::Roman)
    };
    // The character before, a mark being part of its letter (§2.1).
    let mut before = ' ';
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < cs.len() {
        if cs[i] == ' ' {
            let j = cs[i..]
                .iter()
                .position(|&c| c != ' ')
                .map_or(cs.len(), |k| i + k);
            if i > 0 && j < cs.len() {
                let (a, b) = (before, cs[j]);
                let keep = if script(a) == Script::NonRoman && script(b) == Script::NonRoman {
                    false
                } else if mixed(a, b) {
                    kind != 0
                } else {
                    true
                };
                if keep {
                    out.push(' ');
                }
            }
            before = ' ';
            i = j;
        } else {
            if kind == 1 && i > 0 && mixed(before, cs[i]) {
                out.push(' ');
            }
            out.push(cs[i]);
            if i == 0 || !is_mark(cs[i]) {
                before = cs[i];
            }
            i += 1;
        }
    }
    out
}

// -------------------------------------------------------------- code units

/// The integer digits of `|x|`, truncated (`"0"` for zero).
pub fn int_digits(x: &Decimal) -> String {
    let x = x.trunc(0).abs();
    if x.is_zero() {
        return "0".into();
    }
    let (d, e) = x.digits();
    format!("{d}{}", "0".repeat(usize::try_from(e).unwrap_or(0)))
}

/// `Code` (§2.11): the decimal digits of Σ uᵢ × 100000^i; `None` if empty.
pub fn code(s: &str) -> Option<String> {
    let u = units(s);
    let (last, rest) = u.split_last()?;
    let mut out = last.to_string();
    for c in rest.iter().rev() {
        out += &format!("{c:05}");
    }
    Some(out)
}

/// `Char` (§2.11) of a positive integer's digits.
pub fn char_of(digits: &str) -> String {
    let b = digits.as_bytes();
    let units: Vec<u16> = b
        .rchunks(5)
        .map(|g| {
            std::str::from_utf8(g)
                .unwrap_or("0")
                .parse::<u32>()
                .unwrap_or(0)
                % 65536
        })
        .filter(|&u| u != 0)
        .map(|u| u as u16)
        .collect();
    from_units(&units)
}

// ------------------------------------------------------------------- other

fn digit(c: char) -> Option<u8> {
    match c {
        '0'..='9' => Some(c as u8 - b'0'),
        '\u{FF10}'..='\u{FF19}' => Some((c as u32 - 0xFF10) as u8),
        _ => None,
    }
}

/// `SerialIncrement` (§2.13); `inc` is already truncated.
pub fn serial_increment(s: &str, inc: &Decimal) -> String {
    let signed = |x: &Decimal| {
        let sign = if x.is_negative() && !x.is_zero() {
            "-"
        } else {
            ""
        };
        format!("{sign}{}", int_digits(x))
    };
    let cs: Vec<char> = s.chars().collect();
    let Some(j) = cs.iter().rposition(|&c| digit(c).is_some()) else {
        // 🔸 only increment 1 observed.
        return format!("{s}{}", signed(inc));
    };
    let i = cs[..j]
        .iter()
        .rposition(|&c| digit(c).is_none())
        .map_or(0, |k| k + 1);
    let run: String = cs[i..=j]
        .iter()
        .map(|&c| char::from(b'0' + digit(c).unwrap_or(0)))
        .collect();
    let full = cs[i] > '9';
    let mut t = signed(&Decimal::from_digits(false, &run, 0).add(inc));
    let width = j + 1 - i;
    if t.len() < width {
        t = "0".repeat(width - t.len()) + &t;
    }
    if full {
        t = t
            .chars()
            .map(|c| match c {
                '0'..='9' => char::from_u32(0xFF10 + (c as u32 - '0' as u32)).unwrap_or(c),
                c => c,
            })
            .collect();
    }
    let head: String = cs[..i].iter().collect();
    let tail: String = cs[j + 1..].iter().collect();
    head + &t + &tail
}

/// `GetAsURLEncoded` (§2.14).
pub fn url_encoded(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for &b in s.as_bytes() {
        if b.is_ascii_alphanumeric() || b"*'()!-_.~:".contains(&b) {
            out.push(char::from(b));
        } else {
            out += &format!("%{b:02X}");
        }
    }
    out
}
