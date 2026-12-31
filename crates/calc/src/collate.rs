//! Text collation on the clean-room fmcollate (REC-03c): the keys text is
//! compared, sorted and grouped by.
//!
//! - [`primary`]: the index key, case and accents ignored: the order and
//!   groups of a field's index (value lists from a field, SCH-06 §4;
//!   Insert From Index).
//! - [`Key`]: the `SortValues` key (CAL-10b §2.3): the primary weights,
//!   then the accent bytes (backwards in French). Sorting compares both,
//!   [`Key::same`] only the primary weights (`UniqueValues`, §2.4).

pub use fmcollate::Language;

use crate::value::Locale;

/// The file's default text language, from its locale (LOC-01 preset).
// ponytail: the preset stands in for the file's own default language,
// which is not read yet; languages without a preset take English (the
// root table, as French).
pub fn file_language(loc: Locale) -> Language {
    match loc.iso_lang_code.as_str() {
        "fr" => Language::French,
        "de" => Language::German,
        "ja" => Language::Japanese,
        _ => Language::English,
    }
}

type KeyFn = fn(Language, &str) -> Result<Option<Vec<u8>>, fmcollate::Uncovered>;

/// The weights of `s` without the leading `01`; a character the tables
/// do not cover falls back to *Unicode* (code units), as fmfind does.
fn weights(f: KeyFn, lang: Language, s: &str) -> Vec<u8> {
    let k = f(lang, s)
        .or_else(|_| f(Language::Unicode, s))
        .ok()
        .flatten()
        .unwrap_or_default();
    k.get(1..).unwrap_or_default().to_vec()
}

/// The index key of `s` in `lang` (REC-03c §2.8), without its `01`: case
/// and accents ignored in the weighted languages. Ignorable characters
/// give no weight (a value of them only is the empty key).
pub fn primary(lang: Language, s: &str) -> Vec<u8> {
    weights(fmcollate::index_key, lang, s)
}

/// The whole index key of `s` in `lang`; `None` when no character of it
/// has one. A text the tables do not cover takes its *Unicode* key, marked
/// so that it equals no key of `lang`.
pub fn index_key(lang: Language, s: &str) -> Option<Vec<u8>> {
    fmcollate::index_key(lang, s).unwrap_or_else(|_| {
        let mut k = fmcollate::index_key(Language::Unicode, s).ok()??;
        *k.first_mut()? = 2;
        Some(k)
    })
}

/// A `SortValues` key.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Key {
    primary: Vec<u8>,
    accents: Vec<u8>,
}

impl Key {
    /// The key of `s` in `lang`: [`fmcollate::sort_key`] (with the
    /// `SortValues` contractions) and [`fmcollate::sort_accents`].
    pub fn new(lang: Language, s: &str) -> Key {
        // The primary part of *Par défaut* is the root's (REC-03c §2.4);
        // its accents are the accent bytes every language uses.
        let base = if lang == Language::Default {
            Language::English
        } else {
            lang
        };
        Key {
            primary: weights(fmcollate::sort_key, base, s),
            accents: fmcollate::sort_accents(lang, s),
        }
    }

    /// Equal ignoring case and accents (exact for *Unicode*).
    pub fn same(&self, o: &Key) -> bool {
        self.primary == o.primary
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys() {
        let en = |s| Key::new(Language::English, s);
        assert!(en("e") < en("é") && en("é") < en("f"));
        assert!(en("e").same(&en("E")) && en("e").same(&en("é")));
        assert!(en("ß").same(&en("ss")));
        let fr = |s| Key::new(Language::French, s);
        assert!(fr("côte") < fr("coté") && en("coté") < en("côte"));
        let raw = |s| Key::new(Language::Unicode, s);
        assert!(raw("B") < raw("a") && !raw("a").same(&raw("A")));
        let p = |s| primary(Language::French, s);
        assert_eq!(p("Élève"), p("eleve"));
        assert_ne!(p("a"), p("a "));
        assert!(p("a") < p("B") && p("9") < p("a"));
    }
}
