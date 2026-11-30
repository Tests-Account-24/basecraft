//! The comparison strengths of `SortValues` and `UniqueValues` (CAL-10b
//! §2.3–2.4) over fmcollate's weights (REC-03c §2.7–2.8).
//!
//! A key is the primary weights ([`fmcollate::sort_key`]), then the
//! *Par défaut* secondary (accent) bytes of each character: sorting
//! compares both (`e` < `é` < `f`, case ignored), equality only the
//! primary weights (case and accents ignored).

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

/// The primary weights of a run of BMP characters, without the `01`.
fn primary(lang: Language, s: &str) -> Vec<u8> {
    match fmcollate::sort_key(lang, s) {
        Ok(Some(k)) => k.get(1..).unwrap_or_default().to_vec(),
        _ => Vec::new(),
    }
}

/// The key of `s` in `lang`.
pub fn key(s: &str, lang: Language) -> Key {
    // The primary part of *Par défaut* is the root's (REC-03c §2.4); its
    // secondary bytes are added below, as for every language.
    let lang = if lang == Language::Default {
        Language::English
    } else {
        lang
    };
    let mut k = Key::default();
    // 🔸 Characters above U+FFFF have no weights (REC-03c §5): they sort
    // after every weight, by UTF-16 code unit; the BMP runs between them
    // keep their contractions.
    let mut run = String::new();
    for c in s.chars() {
        if u32::from(c) > 0xFFFF && lang != Language::Unicode {
            k.primary.extend(primary(lang, &run));
            run.clear();
            k.primary.extend([0xFF, 0xFF]);
            k.primary.extend(
                c.encode_utf16(&mut [0; 2])
                    .iter()
                    .flat_map(|u| u.to_be_bytes()),
            );
        } else {
            run.push(c);
        }
        if lang != Language::Unicode {
            k.secondary.extend_from_slice(fmcollate::secondary(c));
        }
    }
    k.primary.extend(primary(lang, &run));
    k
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
