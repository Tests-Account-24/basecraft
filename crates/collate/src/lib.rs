//! REC-03c v1.0: FileMaker Pro's collation weights, index languages and
//! locale names.
//!
//! - The tables are the spec's black-box data files, embedded unchanged
//!   (`data/*.tsv`) and parsed on first use.
//! - [`Language`]: the 54 index languages (W3 codes, SCH-03) and `Catalog`,
//!   with their `SortValues` / `UniqueValues` names (§2.1, §2.7).
//! - [`weights`]: one character's weights, root overlaid by the
//!   language's tailoring (§2.2–2.3).
//! - [`index_key`]: the value-index key (REC-03a §2.3), with the one index
//!   contraction, `aa` in Danish and Norwegian (§2.6).
//! - [`sort_key`]: the same plus the `SortValues` contractions (§2.7).
//! - 🔸 Characters above U+FFFF are not covered (§5): every weighted
//!   language gives [`Uncovered`]; *Unicode* encodes them as UTF-16.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::fmt;
use std::sync::OnceLock;

/// The `01` prefix of every key.
pub const PREFIX: u8 = 0x01;

/// A weight word above every weight of the tables (none is `FFFF`): the
/// second word of a `SortValues` contraction, which sorts it after every
/// string starting with its first letter (§2.7: `ch` after `hz`).
const AFTER_ALL: [u8; 2] = [0xFF, 0xFF];

const LANGUAGES: &str = include_str!("../data/languages.tsv");
const ROOT: &str = include_str!("../data/root.tsv");
const SECONDARY: &str = include_str!("../data/par_defaut_secondary.tsv");
const CONTRACTIONS: &str = include_str!("../data/contractions.tsv");

const TAILORINGS: [(&str, &str); 27] = [
    (
        "tailoring_Allemand.tsv",
        include_str!("../data/tailoring_Allemand.tsv"),
    ),
    (
        "tailoring_Arabe.tsv",
        include_str!("../data/tailoring_Arabe.tsv"),
    ),
    (
        "tailoring_Catalan.tsv",
        include_str!("../data/tailoring_Catalan.tsv"),
    ),
    (
        "tailoring_Chinois_Pinyin.tsv",
        include_str!("../data/tailoring_Chinois_Pinyin.tsv"),
    ),
    (
        "tailoring_Chinois_Stroke.tsv",
        include_str!("../data/tailoring_Chinois_Stroke.tsv"),
    ),
    (
        "tailoring_Coreen.tsv",
        include_str!("../data/tailoring_Coreen.tsv"),
    ),
    (
        "tailoring_Croate.tsv",
        include_str!("../data/tailoring_Croate.tsv"),
    ),
    (
        "tailoring_Danois.tsv",
        include_str!("../data/tailoring_Danois.tsv"),
    ),
    (
        "tailoring_Espagnol.tsv",
        include_str!("../data/tailoring_Espagnol.tsv"),
    ),
    (
        "tailoring_Estonien.tsv",
        include_str!("../data/tailoring_Estonien.tsv"),
    ),
    (
        "tailoring_Farsi.tsv",
        include_str!("../data/tailoring_Farsi.tsv"),
    ),
    (
        "tailoring_Finnois.tsv",
        include_str!("../data/tailoring_Finnois.tsv"),
    ),
    (
        "tailoring_Finnois_v-w.tsv",
        include_str!("../data/tailoring_Finnois_v-w.tsv"),
    ),
    (
        "tailoring_Grec_mixte.tsv",
        include_str!("../data/tailoring_Grec_mixte.tsv"),
    ),
    (
        "tailoring_Hongrois.tsv",
        include_str!("../data/tailoring_Hongrois.tsv"),
    ),
    (
        "tailoring_Islandais.tsv",
        include_str!("../data/tailoring_Islandais.tsv"),
    ),
    (
        "tailoring_Japonais.tsv",
        include_str!("../data/tailoring_Japonais.tsv"),
    ),
    (
        "tailoring_Letton.tsv",
        include_str!("../data/tailoring_Letton.tsv"),
    ),
    (
        "tailoring_Lituanien.tsv",
        include_str!("../data/tailoring_Lituanien.tsv"),
    ),
    (
        "tailoring_Polonais.tsv",
        include_str!("../data/tailoring_Polonais.tsv"),
    ),
    (
        "tailoring_Roumain.tsv",
        include_str!("../data/tailoring_Roumain.tsv"),
    ),
    (
        "tailoring_Slovaque.tsv",
        include_str!("../data/tailoring_Slovaque.tsv"),
    ),
    (
        "tailoring_Slovene.tsv",
        include_str!("../data/tailoring_Slovene.tsv"),
    ),
    (
        "tailoring_Tcheque.tsv",
        include_str!("../data/tailoring_Tcheque.tsv"),
    ),
    (
        "tailoring_Thai.tsv",
        include_str!("../data/tailoring_Thai.tsv"),
    ),
    (
        "tailoring_Turc.tsv",
        include_str!("../data/tailoring_Turc.tsv"),
    ),
    (
        "tailoring_Vietnamien.tsv",
        include_str!("../data/tailoring_Vietnamien.tsv"),
    ),
];

/// The raw text of a data file, by its name in `languages.tsv` (tests).
pub fn data_file(name: &str) -> Option<&'static str> {
    match name {
        "languages.tsv" => Some(LANGUAGES),
        "root.tsv" => Some(ROOT),
        "par_defaut_secondary.tsv" => Some(SECONDARY),
        "contractions.tsv" => Some(CONTRACTIONS),
        _ => TAILORINGS.iter().find(|(n, _)| *n == name).map(|(_, s)| *s),
    }
}

/// Code point → key bytes after `01`; `None` = no key (`-`).
pub type Table = BTreeMap<u16, Option<Vec<u8>>>;

fn hex_bytes(s: &str) -> Option<Vec<u8>> {
    if !s.len().is_multiple_of(2) {
        return None;
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok())
        .collect()
}

/// Parses a weight file (`root.tsv`, `tailoring_*.tsv`,
/// `par_defaut_secondary.tsv`): `#` lines are comments, malformed lines
/// are skipped (the tests count the rows).
pub fn parse_table(text: &str) -> Table {
    text.lines()
        .filter(|l| !l.starts_with('#'))
        .filter_map(|l| {
            let (cp, w) = l.trim_end_matches('\r').split_once('\t')?;
            let cp = u16::from_str_radix(cp, 16).ok()?;
            let w = if w == "-" { None } else { Some(hex_bytes(w)?) };
            Some((cp, w))
        })
        .collect()
}

fn root() -> &'static Table {
    static T: OnceLock<Table> = OnceLock::new();
    T.get_or_init(|| parse_table(ROOT))
}

fn secondaries() -> &'static Table {
    static T: OnceLock<Table> = OnceLock::new();
    T.get_or_init(|| parse_table(SECONDARY))
}

fn tailoring(file: &str) -> Option<&'static Table> {
    static T: [OnceLock<Table>; 27] = [const { OnceLock::new() }; 27];
    let i = TAILORINGS.iter().position(|(n, _)| *n == file)?;
    let (_, text) = TAILORINGS.get(i)?;
    Some(T.get(i)?.get_or_init(|| parse_table(text)))
}

/// One row of `languages.tsv`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LanguageInfo {
    /// The French menu name; `None` for `Catalog` (`—`).
    pub menu: Option<&'static str>,
    /// The `SortValues` / `UniqueValues` name.
    pub name: &'static str,
    /// The W3 code; `None` for `Catalog`.
    pub w3: Option<u16>,
    /// The weight table, as written.
    pub table: &'static str,
    /// Code points differing from root; `None` for `Catalog`.
    pub differences: Option<usize>,
}

fn infos() -> &'static [LanguageInfo] {
    static T: OnceLock<Vec<LanguageInfo>> = OnceLock::new();
    T.get_or_init(|| {
        LANGUAGES
            .lines()
            .filter(|l| !l.starts_with('#') && !l.is_empty())
            .filter_map(|l| {
                let c: Vec<&str> = l.trim_end_matches('\r').split('\t').collect();
                let [menu, name, w3, table, diff] = c[..] else {
                    return None;
                };
                Some(LanguageInfo {
                    menu: (menu != "—").then_some(menu),
                    name,
                    w3: u16::from_str_radix(w3, 16).ok(),
                    table,
                    differences: diff.parse().ok(),
                })
            })
            .collect()
    })
}

/// The index languages (§2.1), in the order of the menu and of
/// `languages.tsv`, then `Catalog`. Each variant is the row of the same
/// position in `languages.tsv`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Language {
    Catalan,
    Danish,
    Dutch,
    English,
    Finnish,
    FinnishCustom,
    French,
    German,
    GermanDictionary,
    Icelandic,
    Italian,
    Norwegian,
    Portuguese,
    SpanishTraditional,
    Spanish,
    Swedish,
    SwedishCustom,
    Japanese,
    Chinese,
    ChineseStroke,
    Korean,
    Czech,
    Slovak,
    Hungarian,
    Polish,
    Romanian,
    Slovenian,
    Croatian,
    Turkish,
    Estonian,
    Lithuanian,
    Latvian,
    Serbian,
    Bulgarian,
    Russian,
    Ukrainian,
    Greek,
    GreekMixed,
    Arabic,
    Persian,
    Hebrew,
    Hindi,
    Marathi,
    Bengali,
    Panjabi,
    Gujarati,
    Tamil,
    Telugu,
    Kannada,
    Malayalam,
    Vietnamese,
    Thai,
    /// *Par défaut*, `Unicode_Standard`: root, then `0000` and the accent
    /// bytes (§2.4).
    Default,
    /// *Unicode*, `Unicode_Raw`: UTF-16 code units (§2.5).
    Unicode,
    /// `Catalog`: a `SortValues` name with no index language (§2.7).
    Catalog,
}

impl Language {
    pub const ALL: [Self; 55] = {
        use Language::*;
        [
            Catalan,
            Danish,
            Dutch,
            English,
            Finnish,
            FinnishCustom,
            French,
            German,
            GermanDictionary,
            Icelandic,
            Italian,
            Norwegian,
            Portuguese,
            SpanishTraditional,
            Spanish,
            Swedish,
            SwedishCustom,
            Japanese,
            Chinese,
            ChineseStroke,
            Korean,
            Czech,
            Slovak,
            Hungarian,
            Polish,
            Romanian,
            Slovenian,
            Croatian,
            Turkish,
            Estonian,
            Lithuanian,
            Latvian,
            Serbian,
            Bulgarian,
            Russian,
            Ukrainian,
            Greek,
            GreekMixed,
            Arabic,
            Persian,
            Hebrew,
            Hindi,
            Marathi,
            Bengali,
            Panjabi,
            Gujarati,
            Tamil,
            Telugu,
            Kannada,
            Malayalam,
            Vietnamese,
            Thai,
            Default,
            Unicode,
            Catalog,
        ]
    };

    /// Its row of `languages.tsv`.
    pub fn info(self) -> Option<&'static LanguageInfo> {
        infos().get(self as usize)
    }

    /// The `SortValues` / `UniqueValues` name.
    pub fn name(self) -> &'static str {
        self.info().map_or("", |i| i.name)
    }

    /// The French menu name (`None` for `Catalog`).
    pub fn menu_name(self) -> Option<&'static str> {
        self.info()?.menu
    }

    /// The W3 code (`None` for `Catalog`).
    pub fn w3(self) -> Option<u16> {
        self.info()?.w3
    }

    pub fn from_w3(code: u16) -> Option<Self> {
        Self::ALL.into_iter().find(|l| l.w3() == Some(code))
    }

    /// A `SortValues` name, case-insensitively (§2.7). Padded names,
    /// French menu names, `Default`, `Unicode`, `""` and unknown names
    /// give `None`.
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|l| !name.is_empty() && l.name().eq_ignore_ascii_case(name))
    }

    /// From a French menu name, as `contractions.tsv` names languages.
    pub fn from_menu_name(menu: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|l| l.menu_name() == Some(menu))
    }

    /// Every language but [`Language::Unicode`] uses weights.
    pub fn weighted(self) -> bool {
        self != Self::Unicode
    }

    /// The tailoring table, if the language has one.
    pub fn tailoring(self) -> Option<&'static Table> {
        static T: [OnceLock<Option<&'static Table>>; 55] = [const { OnceLock::new() }; 55];
        *T.get(self as usize)?
            .get_or_init(|| tailoring(self.info()?.table))
    }
}

/// A character the tables do not cover (🔸 above U+FFFF, §5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Uncovered(pub char);

impl fmt::Display for Uncovered {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "no collation weight for U+{:04X}", u32::from(self.0))
    }
}

impl std::error::Error for Uncovered {}

/// CR, LF, U+2028 and U+2029: the empty key `01` (§2.2).
pub fn is_separator(c: char) -> bool {
    matches!(c, '\r' | '\n' | '\u{2028}' | '\u{2029}')
}

/// The weights of `c` in `lang`, after the `01` prefix: `None` for an
/// ignorable character (no key), empty for a value separator. For
/// [`Language::Default`], the primary part only (see [`secondary`]). For
/// [`Language::Unicode`], the UTF-16BE units (U+FFFF gives `FFFE`, §2.5).
pub fn weights(lang: Language, c: char) -> Result<Option<Cow<'static, [u8]>>, Uncovered> {
    if is_separator(c) {
        return Ok(Some(Cow::Borrowed(&[])));
    }
    if lang == Language::Unicode {
        if c == '\u{FFFF}' {
            return Ok(Some(Cow::Borrowed(&[0xFF, 0xFE])));
        }
        let units = c
            .encode_utf16(&mut [0; 2])
            .iter()
            .flat_map(|u| u.to_be_bytes())
            .collect();
        return Ok(Some(Cow::Owned(units)));
    }
    let cp = u16::try_from(u32::from(c)).map_err(|_| Uncovered(c))?;
    // 🔸 Catalog: only `ı` = `i` is known (§2.7); otherwise root.
    if lang == Language::Catalog && c == 'ı' {
        return weights(Language::Catalog, 'i');
    }
    let row = lang
        .tailoring()
        .and_then(|t| t.get(&cp))
        .or_else(|| root().get(&cp))
        .ok_or(Uncovered(c))?;
    Ok(row.as_deref().map(Cow::Borrowed))
}

/// The *Par défaut* secondary bytes of `c` (§2.4), empty when none.
pub fn secondary(c: char) -> &'static [u8] {
    u16::try_from(u32::from(c))
        .ok()
        .and_then(|cp| secondaries().get(&cp))
        .and_then(|w| w.as_deref())
        .unwrap_or_default()
}

/// The contraction at the start of `rest`: (characters used, weights).
fn contraction(lang: Language, rest: &[char], sort: bool) -> Option<(usize, Vec<u8>)> {
    use Language::*;
    let pair = match rest {
        [a, b, ..] => (*a, *b),
        _ => return None,
    };
    let after = |c: char| Some((2, [weights(lang, c).ok()??.as_ref(), &AFTER_ALL].concat()));
    match (lang, pair) {
        // §2.6: the only index contraction; `aA` was not observed.
        (Danish | Norwegian, ('a', 'a') | ('A', 'a') | ('A', 'A')) => {
            Some((2, weights(lang, 'å').ok()??.into_owned()))
        }
        // §2.7, `SortValues` only; 🔸 every case pairing presumed.
        (Czech | Slovak, ('c' | 'C', 'h' | 'H')) if sort => after('h'),
        (SpanishTraditional, ('c' | 'C', 'h' | 'H')) if sort => after('c'),
        (SpanishTraditional, ('l' | 'L', 'l' | 'L')) if sort => after('l'),
        _ => None,
    }
}

fn key(lang: Language, text: &str, sort: bool) -> Result<Option<Vec<u8>>, Uncovered> {
    let chars: Vec<char> = text.chars().collect();
    let (mut prim, mut sec, mut any) = (Vec::new(), Vec::new(), false);
    let mut i = 0;
    while let Some(&c) = chars.get(i) {
        if let Some((n, w)) = contraction(lang, chars.get(i..).unwrap_or_default(), sort) {
            prim.extend(w);
            any = true;
            i += n;
            continue;
        }
        if let Some(w) = weights(lang, c)? {
            prim.extend_from_slice(&w);
            any = true;
        }
        if lang == Language::Default {
            let s = secondary(c);
            any |= !s.is_empty();
            sec.extend_from_slice(s);
        }
        i += 1;
    }
    if !any {
        return Ok(None);
    }
    let mut out = vec![PREFIX];
    out.extend(prim);
    // A value of separators only stays `01` (§2.2).
    if lang == Language::Default && out.len() + sec.len() > 1 {
        out.extend_from_slice(&[0, 0]);
        out.extend(sec);
    }
    Ok(Some(out))
}

/// The value-index key of `text` in `lang`: `01` and the weights of each
/// character, ignorables skipped (§2.8), untruncated. *Par défaut* adds
/// `0000` and the characters' secondary bytes, concatenated (🔸 §2.4: no
/// compression rule beyond the observed single characters). `None` when
/// the text has no key: empty, or ignorable characters only.
pub fn index_key(lang: Language, text: &str) -> Result<Option<Vec<u8>>, Uncovered> {
    key(lang, text, false)
}

/// The `SortValues` key: [`index_key`] plus the contractions of §2.7
/// (`ch` in Czech, Slovak and Spanish traditional, `ll` in Spanish
/// traditional), each sorting after every string of its first letter.
/// Primary strength only: the accent and case ties of CAL-10b are the
/// caller's.
pub fn sort_key(lang: Language, text: &str) -> Result<Option<Vec<u8>>, Uncovered> {
    key(lang, text, true)
}
