//! What a word is made of (CAL-10b §2.5), for the word functions
//! (`cal01::words`), the word index and the finds.

/// Combining marks (general category M), the blocks of the scripts in use.
// ponytail: partial table (Latin, Greek, Cyrillic, Hebrew, Arabic, Indic,
// Thai, generic combining blocks, variation selectors); full Unicode M
// table when another script needs it.
const MARKS: &[(u32, u32)] = &[
    (0x0300, 0x036F),
    (0x0483, 0x0489),
    (0x0591, 0x05BD),
    (0x05BF, 0x05BF),
    (0x05C1, 0x05C2),
    (0x05C4, 0x05C5),
    (0x05C7, 0x05C7),
    (0x0610, 0x061A),
    (0x064B, 0x065F),
    (0x0670, 0x0670),
    (0x06D6, 0x06DC),
    (0x06DF, 0x06E4),
    (0x06E7, 0x06E8),
    (0x06EA, 0x06ED),
    (0x0900, 0x0903),
    (0x093A, 0x093C),
    (0x093E, 0x094F),
    (0x0951, 0x0957),
    (0x0962, 0x0963),
    (0x0981, 0x0983),
    (0x09BC, 0x09BC),
    (0x09BE, 0x09CD),
    (0x0E31, 0x0E31),
    (0x0E34, 0x0E3A),
    (0x0E47, 0x0E4E),
    (0x1AB0, 0x1AFF),
    (0x1DC0, 0x1DFF),
    (0x20D0, 0x20F0),
    (0x302A, 0x302F),
    (0x3099, 0x309A),
    (0xFE00, 0xFE0F),
    (0xFE20, 0xFE2F),
    (0xE0100, 0xE01EF),
];

pub fn is_mark(c: char) -> bool {
    let u = c as u32;
    MARKS.iter().any(|&(lo, hi)| (lo..=hi).contains(&u))
}

/// The class of a word character.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Class {
    Letter,
    Digit,
    Han,
    Hiragana,
    Katakana,
    Emoji,
}

/// `None` for what separates words.
pub fn class(c: char) -> Option<Class> {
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
pub fn script(c: Class) -> Class {
    if c == Class::Digit { Class::Letter } else { c }
}

/// Whether `j` between `a` and `b` joins them (§2.5 *Joiners*). `fr`: the
/// fr-FR rules (apostrophe and digit `.` separate).
pub fn joiner(a: Class, j: char, b: Class, fr: bool) -> bool {
    use Class::{Digit, Letter};
    match (j, a, b) {
        ('.', Letter, Letter) => true,
        ('.', Digit, Digit) => !fr,
        ('\'' | '\u{2019}', Letter, Letter) => !fr,
        (',' | ':' | '/' | '-', Digit, Digit) => true,
        _ => false,
    }
}
