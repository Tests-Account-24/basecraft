//! Text collation of `SortValues` and `UniqueValues` (CAL-10b §2.3–2.4),
//! over the weights REC-03a §4 observed ([`crate::weights`]).
//!
//! A key is the primary weights of the text, then one secondary (accent)
//! entry per character: sorting compares both (`e` < `é` < `f`, case
//! ignored), equality only the primary weights (case and accents ignored).
//! A base letter followed by a combining accent is composed with it
//! (REC-03a §2.3: canonical), so `e` + U+0301 keys as `é`.

use crate::text::{is_mark, lower_char};
use crate::weights::{ROWS, Row};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Collation {
    /// `English`, `French`, `Unicode_Standard`: the Français = Anglais
    /// weights.
    Default,
    German,
    Swedish,
    /// `Unicode_Raw`: code point order, exact equality.
    Raw,
}

impl Collation {
    /// A `locale` parameter (CAL-10b v1.0.1 §2.3); `None` for an unknown
    /// name. Names are matched ignoring case; the empty name is the
    /// default. Real language names are accepted: those REC-03a gives no
    /// weights for ([`OTHER_LANGUAGES`]) use the default weights (🔸).
    pub fn named(name: &str) -> Option<Self> {
        let n = name.to_ascii_lowercase();
        Some(match n.as_str() {
            "" | "english" | "french" | "unicode_standard" => Collation::Default,
            "german" => Collation::German,
            "swedish" => Collation::Swedish,
            "unicode_raw" => Collation::Raw,
            _ if OTHER_LANGUAGES.contains(&n.as_str()) => Collation::Default,
            _ => return None,
        })
    }
}

/// 🔸 Indexing languages accepted as `locale` names without observed
/// weights, lowercase. CAL-10b names only `Spanish` and `Japanese`; the rest
/// is a list of real language names (SCH-03: about 60 languages), so a
/// real name missing here still gives `?`.
pub const OTHER_LANGUAGES: &[&str] = &[
    "arabic",
    "bengali",
    "bulgarian",
    "catalan",
    "chinese",
    "croatian",
    "czech",
    "danish",
    "dutch",
    "estonian",
    "finnish",
    "greek",
    "gujarati",
    "hebrew",
    "hindi",
    "hungarian",
    "icelandic",
    "indonesian",
    "italian",
    "japanese",
    "kannada",
    "korean",
    "latvian",
    "lithuanian",
    "malayalam",
    "marathi",
    "norwegian",
    "persian",
    "polish",
    "portuguese",
    "punjabi",
    "romanian",
    "russian",
    "serbian",
    "slovak",
    "slovenian",
    "spanish",
    "tamil",
    "telugu",
    "thai",
    "turkish",
    "ukrainian",
    "urdu",
    "vietnamese",
];

#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Key {
    primary: Vec<u32>,
    secondary: Vec<Vec<u8>>,
}

impl Key {
    /// Equal ignoring case and accents.
    pub fn same(&self, o: &Key) -> bool {
        self.primary == o.primary
    }
}

fn row(c: char) -> Option<&'static Row> {
    ROWS.binary_search_by_key(&c, |r| r.c)
        .ok()
        .map(|i| &ROWS[i])
}

/// The secondary bytes of a combining accent, those of the precomposed
/// letters of REC-03a §4.
fn accent(c: char) -> Option<&'static [u8]> {
    Some(match c {
        '\u{300}' => &[0x01, 0x16],
        '\u{301}' => &[0x01, 0x13],
        '\u{302}' => &[0x01, 0x1D],
        '\u{303}' => &[0x01, 0x2F],
        '\u{304}' => &[0x01, 0x3C],
        '\u{306}' => &[0x01, 0x18],
        '\u{307}' => &[0x01, 0x33],
        '\u{308}' => &[0x01, 0x28],
        '\u{30A}' => &[0x01, 0x24],
        '\u{30B}' => &[0x01, 0x2E],
        '\u{30C}' => &[0x01, 0x22],
        '\u{327}' => &[0x01, 0x37],
        '\u{328}' => &[0x01, 0x3A],
        _ => return None,
    })
}

fn primary(r: &Row, coll: Collation) -> &'static [u16] {
    match coll {
        Collation::German => r.de.unwrap_or(r.p),
        Collation::Swedish => r.sv.unwrap_or(r.p),
        _ => r.p,
    }
}

/// The key of `s` (not for [`Collation::Raw`], which compares the text).
pub fn key(s: &str, coll: Collation) -> Key {
    let mut k = Key::default();
    // The last base character's row and how many primary weights it gave.
    let mut prev: Option<(&Row, usize)> = None;
    for c in s.chars() {
        if is_mark(c) {
            let acc = accent(c);
            let composed = match (prev, acc) {
                (Some((p, _)), Some(a)) if p.s.is_empty() => {
                    ROWS.iter().find(|r| r.p == p.p && r.s == a)
                }
                _ => None,
            };
            if let (Some(r), Some((_, n))) = (composed, prev) {
                k.primary.truncate(k.primary.len() - n);
                let w = primary(r, coll);
                k.primary.extend(w.iter().map(|&w| u32::from(w)));
                if let Some(last) = k.secondary.last_mut() {
                    *last = r.s.to_vec();
                }
                prev = Some((r, w.len()));
                continue;
            }
            // 🔸 other marks: no primary weight, their code point as accent.
            let bytes = acc.map_or_else(|| (c as u32).to_be_bytes().to_vec(), <[u8]>::to_vec);
            match k.secondary.last_mut() {
                Some(last) => last.extend(bytes),
                None => k.secondary.push(bytes),
            }
            prev = None;
            continue;
        }
        match row(c).or_else(|| row(lower_char(c))) {
            Some(r) => {
                let w = primary(r, coll);
                k.primary.extend(w.iter().map(|&w| u32::from(w)));
                k.secondary.push(r.s.to_vec());
                prev = Some((r, w.len()));
            }
            None => {
                // 🔸 characters REC-03a did not observe: after every observed
                // weight, by lowercase code point.
                k.primary.push(0x1_0000 + lower_char(c) as u32);
                k.secondary.push(Vec::new());
                prev = None;
            }
        }
    }
    k
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys() {
        let d = |s| key(s, Collation::Default);
        assert!(d("e") < d("é") && d("é") < d("f"));
        assert!(d("e").same(&d("E")) && d("e").same(&d("é")));
        assert_eq!(d("e\u{301}"), d("é"));
        assert!(d("ss") < d("ß") && d("ß") < d("st") && d("ß").same(&d("ss")));
        assert!(d("a b") < d("a-b") && d("a-b") < d("ab"));
        let sv = |s| key(s, Collation::Swedish);
        assert!(sv("z") < sv("ö") && sv("z") < sv("o\u{308}"));
        assert!(key("ö", Collation::German) < key("z", Collation::German));
    }
}
