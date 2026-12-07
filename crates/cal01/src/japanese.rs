//! CAL-23 v1.1: the Japanese functions.
//!
//! - Dates (§2.1): `DayNameJ`, `MonthNameJ`, `YearName` on a day serial.
//! - Kana and width (§2.2): character by character; only what the spec
//!   lists converts, everything else is left as it is.
//! - Numbers (§2.3): `KanjiNumeral` digit by digit, `NumToJText` from the
//!   sign, integer digits and fraction digits of the number.
//! - `Furigana` (§2.4): always empty (no IME reading, 🔸).

/// Name and parameter range of each function.
pub const FUNCTIONS: &[(&str, usize, usize)] = &[
    ("DayNameJ", 1, 1),
    ("Furigana", 1, 2),
    ("Hiragana", 1, 1),
    ("KanaHankaku", 1, 1),
    ("KanaZenkaku", 1, 1),
    ("KanjiNumeral", 1, 1),
    ("Katakana", 1, 1),
    ("MonthNameJ", 1, 1),
    ("NumToJText", 3, 3),
    ("RomanHankaku", 1, 1),
    ("RomanZenkaku", 1, 1),
    ("YearName", 2, 2),
];

pub(crate) fn is_japanese(f: &str) -> bool {
    FUNCTIONS.iter().any(|(n, ..)| *n == f)
}

// ------------------------------------------------------------------ dates

/// `月曜日` … for a day serial.
pub fn day_name_j(serial: i64) -> String {
    const D: [&str; 7] = ["日", "月", "火", "水", "木", "金", "土"];
    format!("{}曜日", D[(cal15::cal::day_of_week(serial) - 1) as usize])
}

/// `2月`, `12月`.
pub fn month_name_j(serial: i64) -> String {
    format!("{}月", cal15::cal::ymd(serial).1)
}

/// The Japanese era year (§2.1): format 1 `(令)8`, 2 `R8`, any other 0
/// `令和8`. Year 1 is `元` in formats 0 and 1.
pub fn year_name(serial: i64, format: i64) -> String {
    // (first day, kanji, format-1 abbreviation, letter)
    // 🔸 大 / 昭 / 平: expected by the spec (§5), not observed.
    const ERAS: [(i64, i64, i64, &str, &str, &str); 5] = [
        (1868, 9, 8, "明治", "明", "M"),
        (1912, 7, 30, "大正", "大", "T"),
        (1926, 12, 25, "昭和", "昭", "S"),
        (1989, 1, 8, "平成", "平", "H"),
        (2019, 5, 1, "令和", "令", "R"),
    ];
    let y = cal15::cal::ymd(serial).0;
    let era = ERAS
        .iter()
        .rev()
        .find(|(ey, em, ed, ..)| serial >= cal15::cal::serial(*ey, *em, *ed));
    let Some(&(ey, _, _, kanji, abbr, letter)) = era else {
        return match format {
            1 => format!("(西){y}"),
            2 => format!("{y} CE"),
            _ => format!("西暦{y}"),
        };
    };
    let n = y - ey + 1;
    let year = if n == 1 && format != 2 {
        "元".to_string()
    } else {
        n.to_string()
    };
    match format {
        1 => format!("({abbr}){year}"),
        2 => format!("{letter}{year}"),
        _ => format!("{kanji}{year}"),
    }
}

// ------------------------------------------------------- kana and width

/// Half-width katakana U+FF66–FF9D, in code-point order, as full width.
const HALF_TO_FULL: &str = "ヲァィゥェォャュョッーアイウエオカキクケコサシスセソタチツテトナニヌネノハヒフヘホマミムメモヤユヨラリルレロワン";
const HALF_FIRST: u32 = 0xFF66;
const VOICED: char = '\u{FF9E}';
const SEMI_VOICED: char = '\u{FF9F}';

fn half_to_full(c: char) -> Option<char> {
    let i = (c as u32).checked_sub(HALF_FIRST)?;
    HALF_TO_FULL.chars().nth(i as usize)
}

fn full_to_half(c: char) -> Option<char> {
    let i = HALF_TO_FULL.chars().position(|f| f == c)?;
    char::from_u32(HALF_FIRST + i as u32)
}

/// Bases with a voiced form at code + 1: カ…ト, ハ…ホ (with a
/// semi-voiced form at + 2 for ハ…ホ).
fn has_voiced(c: char) -> bool {
    "カキクケコサシスセソタチツテト".contains(c) || is_ha_row(c)
}

fn is_ha_row(c: char) -> bool {
    "ハヒフヘホ".contains(c)
}

fn shift(c: char, by: i64) -> char {
    char::from_u32((c as i64 + by) as u32).unwrap_or(c)
}

/// The full-width form of a half-width kana and the following mark, with
/// how many characters it used.
fn zenkaku_at(c: char, next: Option<char>) -> Option<(char, usize)> {
    let f = half_to_full(c)?;
    Some(match next {
        Some(VOICED) if f == 'ウ' => ('ヴ', 2),
        Some(VOICED) if has_voiced(f) => (shift(f, 1), 2),
        Some(SEMI_VOICED) if is_ha_row(f) => (shift(f, 2), 2),
        _ => (f, 1),
    })
}

/// `KanaZenkaku`: half-width katakana to full width, combining a
/// following `ﾞ` / `ﾟ`, and `･` to `・`; other punctuation, lone marks and
/// ASCII unchanged.
pub fn kana_zenkaku(s: &str) -> String {
    map_halfwidth(s, |f| f, |c| if c == '･' { '・' } else { c })
}

/// Half-width kana through `zenkaku_at` then `g`, other characters
/// through `other`.
fn map_halfwidth(s: &str, g: impl Fn(char) -> char, other: impl Fn(char) -> char) -> String {
    let cs: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < cs.len() {
        match zenkaku_at(cs[i], cs.get(i + 1).copied()) {
            Some((f, n)) => {
                out.push(g(f));
                i += n;
            }
            None => {
                out.push(other(cs[i]));
                i += 1;
            }
        }
    }
    out
}

fn katakana_to_hiragana(c: char) -> char {
    if ('ァ'..='ヶ').contains(&c) {
        shift(c, -0x60)
    } else {
        c
    }
}

/// `Hiragana`: full- and half-width katakana to hiragana. 🔸 A half-width
/// `ｳﾞ` gives the katakana `ヴ` (observed), a full-width `ヴ` gives `ゔ`.
pub fn hiragana(s: &str) -> String {
    let half = |f| {
        if f == 'ヴ' {
            f
        } else {
            katakana_to_hiragana(f)
        }
    };
    map_halfwidth(s, half, katakana_to_hiragana)
}

/// `Katakana`: hiragana (ぁ…ゖ, `ゝゞ`) to full-width katakana.
pub fn katakana(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            'ぁ'..='ゖ' | 'ゝ' | 'ゞ' => shift(c, 0x60),
            _ => c,
        })
        .collect()
}

/// `KanaHankaku`: full-width katakana, `ー` and `・` to half width, voiced
/// and semi-voiced ones as two characters; `ヰヱ`, other punctuation,
/// full-width Latin and the ideographic space unchanged.
pub fn kana_hankaku(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if c == '・' {
            out.push('･');
            continue;
        }
        if let Some(h) = full_to_half(c) {
            out.push(h);
            continue;
        }
        let (base, mark) = match c {
            'ヴ' => ('ウ', VOICED),
            _ if has_voiced(shift(c, -1)) => (shift(c, -1), VOICED),
            _ if is_ha_row(shift(c, -2)) => (shift(c, -2), SEMI_VOICED),
            _ => {
                out.push(c);
                continue;
            }
        };
        match full_to_half(base) {
            Some(h) => {
                out.push(h);
                out.push(mark);
            }
            None => out.push(c),
        }
    }
    out
}

/// `RomanHankaku`: full-width ASCII U+FF01–FF5E and U+3000 to ASCII.
pub fn roman_hankaku(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '\u{FF01}'..='\u{FF5E}' => shift(c, -0xFEE0),
            '\u{3000}' => ' ',
            _ => c,
        })
        .collect()
}

/// `RomanZenkaku`: ASCII `!`…`~` to full width, the space to U+3000.
pub fn roman_zenkaku(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '!'..='~' => shift(c, 0xFEE0),
            ' ' => '\u{3000}',
            _ => c,
        })
        .collect()
}

// ---------------------------------------------------------------- numbers

const KANJI: [char; 10] = ['〇', '一', '二', '三', '四', '五', '六', '七', '八', '九'];

/// `KanjiNumeral`: each ASCII or full-width digit to its kanji.
pub fn kanji_numeral(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '0'..='9' => KANJI[c as usize - '0' as usize],
            '０'..='９' => KANJI[c as usize - '０' as usize],
            _ => c,
        })
        .collect()
}

/// A digit `d` (0–9) in type `t`.
fn digit(d: u8, t: i64) -> char {
    // v1.1 (J17): only 1, 2, 3 and 5 have formal forms.
    const DAIJI: [char; 10] = ['〇', '壱', '弐', '参', '四', '伍', '六', '七', '八', '九'];
    match t {
        1 => shift('０', i64::from(d)),
        2 => KANJI[d as usize],
        3 => DAIJI[d as usize],
        _ => (b'0' + d) as char,
    }
}

/// `NumToJText` (§2.3) of a number given as its sign, integer digits
/// (ASCII, no leading zero, `0` for zero) and fraction digits. A
/// separator or type outside 0–3 counts as 0.
pub fn num_to_jtext(negative: bool, int: &str, frac: &str, sep: i64, t: i64) -> String {
    let sep = if (0..=3).contains(&sep) { sep } else { 0 };
    let t = if (0..=3).contains(&t) { t } else { 0 };
    let ds: Vec<u8> = int.bytes().map(|b| b - b'0').collect();
    let mut out = String::new();
    if negative {
        out.push(if t == 1 { '－' } else { '-' });
    }
    let plain = |ds: &[u8]| ds.iter().map(|&d| digit(d, t)).collect::<String>();
    match sep {
        _ if ds.iter().all(|&d| d == 0) => out.push(digit(0, t)),
        1 => {
            let comma = if t == 1 { '，' } else { ',' };
            for (i, &d) in ds.iter().enumerate() {
                if i > 0 && (ds.len() - i).is_multiple_of(3) {
                    out.push(comma);
                }
                out.push(digit(d, t));
            }
        }
        2 | 3 => {
            // 🔸 beyond 垓 (10^24) the top group keeps all its digits.
            let units = ["", "万", "億", "兆", "京", "垓"];
            let n = ds.len();
            let groups = n.div_ceil(4).min(units.len());
            for g in (0..groups).rev() {
                let lo = n.saturating_sub(4 * g + 4);
                let lo = if g == groups - 1 { 0 } else { lo };
                let group = &ds[lo..n - 4 * g];
                let start = group.iter().position(|&d| d != 0);
                let Some(start) = start else { continue };
                if sep == 2 {
                    out += &plain(&group[start..]);
                } else {
                    out += &places(group, t);
                }
                out += match (units[g], sep, t) {
                    ("万", 3, 3) => "萬",
                    (u, ..) => u,
                };
            }
        }
        _ => out += &plain(&ds),
    }
    if !frac.is_empty() {
        out.push(if t == 1 { '．' } else { '.' });
        out += &plain(&frac.bytes().map(|b| b - b'0').collect::<Vec<_>>());
    }
    out
}

/// One group with `千百十` (`阡陌拾` in type 3), zero places skipped and,
/// in types 0–2, no leading 1 before a place unit (J16).
fn places(group: &[u8], t: i64) -> String {
    let units: [&str; 4] = if t == 3 {
        ["", "拾", "陌", "阡"]
    } else {
        ["", "十", "百", "千"]
    };
    let mut out = String::new();
    let n = group.len();
    for (i, &d) in group.iter().enumerate() {
        let p = n - 1 - i;
        if d == 0 {
            continue;
        }
        if p > 3 {
            // Digits above 千 (only past 垓): written plainly.
            out.push(digit(d, t));
            continue;
        }
        if !(t != 3 && d == 1 && p > 0) {
            out.push(digit(d, t));
        }
        out += units[p];
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tables() {
        assert_eq!(
            kana_hankaku("ガパヴーヰヱ、。「」ＡＢ　ヲン"),
            "ｶﾞﾊﾟｳﾞｰヰヱ、。「」ＡＢ　ｦﾝ"
        );
        assert_eq!(kana_zenkaku("ｶﾞﾊﾟｳﾞﾞｱﾟ､｡｢｣ ｰ"), "ガパヴﾞアﾟ､｡｢｣ ー");
        // J18, J19 (v1.1): only the middle dot changes among punctuation.
        assert_eq!(kana_hankaku("ヴァ・ヵ"), "ｳﾞｧ･ヵ");
        assert_eq!(kana_zenkaku("ｳﾞｧ･"), "ヴァ・");
        assert_eq!(kana_zenkaku("ｰ･｡､｢｣"), "ー・｡､｢｣");
        assert_eq!(kana_hankaku("ー・。、「」"), "ｰ･。、「」");
        assert_eq!(katakana("・"), "・");
        assert_eq!(hiragana("･"), "･");
        assert_eq!(hiragana("ヴァヵヶｳﾞ"), "ゔぁゕゖヴ");
        assert_eq!(katakana("ひらがなゔぁゕゖゝゞ"), "ヒラガナヴァヵヶヽヾ");
        assert_eq!(roman_zenkaku("~\\'\" ¥ｱ"), "～＼＇＂\u{3000}¥ｱ");
        assert_eq!(roman_hankaku("ＡＢ\u{3000}～ア"), "AB ~ア");
        assert_eq!(kanji_numeral("1.5 -3 ０１２"), "一.五 -三 〇一二");
    }
}
