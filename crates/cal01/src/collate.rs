//! The comparison strengths of `SortValues` and `UniqueValues` (CAL-10b
//! §2.3–2.4) over fmcollate's weights (REC-03c §2.7–2.8).
//!
//! A key is the primary weights ([`fmcollate::sort_key`]), then the
//! accent bytes ([`fmcollate::sort_accents`], backwards in French):
//! sorting compares both (`e` < `é` < `f`, case ignored), equality only
//! the primary weights (case and accents ignored).

use fmcollate::Language;

/// The language of a `locale` parameter (REC-03c §2.7); `None` gives `?`.
/// 🔸 `""`, the file's default, is taken as `English` (the root table, as
/// French): the file's language is not in the context.
pub fn named(name: &str) -> Option<Language> {
    if name.is_empty() {
        Some(Language::English)
    } else {
        Language::from_name(name)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Key {
    primary: Vec<u8>,
    secondary: Vec<u8>,
}

impl Key {
    /// Equal ignoring case and accents (exact for `Unicode_Raw`).
    pub fn same(&self, o: &Key) -> bool {
        self.primary == o.primary
    }
}

/// The key of `s` in `lang`.
pub fn key(s: &str, lang: Language) -> Key {
    // The primary part of *Par défaut* is the root's (REC-03c §2.4); its
    // accent bytes are those of every language.
    let lang = if lang == Language::Default {
        Language::English
    } else {
        lang
    };
    let primary = match fmcollate::sort_key(lang, s) {
        Ok(k) => k.and_then(|k| k.get(1..).map(<[u8]>::to_vec)),
        // 🔸 A character above U+FFFF outside REC-03c §2.4b: the value
        // sorts after every weight, by UTF-16 code unit.
        Err(_) => Some(
            [0xFF, 0xFF]
                .into_iter()
                .chain(s.encode_utf16().flat_map(u16::to_be_bytes))
                .collect(),
        ),
    };
    Key {
        primary: primary.unwrap_or_default(),
        secondary: fmcollate::sort_accents(lang, s),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys() {
        let d = |s| key(s, Language::English);
        assert!(d("e") < d("é") && d("é") < d("f"));
        assert!(d("e").same(&d("E")) && d("e").same(&d("é")));
        assert!(d("e\u{301}").same(&d("é")));
        assert!(d("ss") < d("ß") && d("ß") < d("st") && d("ß").same(&d("ss")));
        assert!(d("a b") < d("a-b") && d("a-b") < d("ab"));
        assert!(d("z") < d("😀") && d("a😀") < d("b"));
        // REC-03c v1.1 §2.7.
        assert!(d("가") < d("😀") && d("\u{FFFF}") < d("1") && d("\u{FFFD}") < d("1"));
        assert!(d("𝐀").same(&d("a")) && d("z") < d("\u{20000}"));
        let fr = |s| key(s, Language::French);
        assert!(fr("côte") < fr("coté") && d("coté") < d("côte"));
        let sv = |s| key(s, Language::Swedish);
        assert!(sv("z") < sv("ö") && !sv("o").same(&sv("ö")));
        assert!(key("ö", Language::German) < key("z", Language::German));
        let cs = |s| key(s, Language::Czech);
        assert!(cs("hz") < cs("ch") && cs("ch") < cs("i"));
        let raw = |s| key(s, Language::Unicode);
        assert!(raw("B") < raw("a") && !raw("a").same(&raw("A")));
        assert_eq!(named("ENGLISH"), Some(Language::English));
        assert_eq!(named("Français"), None);
        assert_eq!(named(" English "), None);
    }
}
