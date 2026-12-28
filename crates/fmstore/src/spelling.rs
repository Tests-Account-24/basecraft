//! LOC-03 v1.1: the spell checker.
//!
//! - [`UserDictionary`]: the `.upr` user dictionary (§2.5), read and written
//!   byte for byte: a fixed header line, then `#word#0` CR LF lines in
//!   Windows-1252, in [`upr_order`]. The `0` (🔸) is kept as read. Its
//!   *Exporter…* / *Importer…* files (§2.5.1): [`UserDictionary::export`],
//!   [`UserDictionary::import`].
//! - [`words`]: the checker's word splitting (§2.3).
//! - [`check`] → [`SpellReport`], and [`SpellCheck`], the *Orthographe*
//!   dialog's walk with its counters and status texts.
//! - [`SpellSession`]: *Ignorer tout* (session-long) and the *Bip* choice,
//!   not stored in the file (🔸 §5).
//!
//! BaseCraft ships no dictionary: the main one comes through [`Dictionary`].
//! The underline file option is in [`crate::file_options`].
//!
//! 🔸 Not observed, chosen here:
//! - a joiner (`'`, `’`, `-`, `@`, `"`) at a word's edge stays in the word;
//! - a run with no letter (digits, a lone `-`) is not a word;
//! - dictionaries and *Ignorer tout* match the exact word, case included;
//! - a user word holding `#`, CR or LF is refused (it would break the line).

use std::cmp::Ordering;
use std::collections::{BTreeMap, HashSet};
use std::ops::Range;

use crate::textio::CP1252;

/// The fixed first line of a `.upr` file, 47 bytes (§2.5).
pub const UPR_HEADER: &[u8] = b"#HEADER START#2#0#0#0#=#0#0#0#0#0#HEADER END#\r\n";

/// *Etat :* while a word is shown.
pub const STATUS_QUESTIONABLE: &str = "Mot douteux";
/// *Etat :* at the end.
pub const STATUS_DONE: &str = "Vérification terminée";

/// `n mot(s) vérifié(s)`.
pub fn checked_text(n: usize) -> String {
    format!("{n} mot(s) vérifié(s)")
}

/// `n Douteux`.
pub fn questionable_text(n: usize) -> String {
    format!("{n} Douteux")
}

/// A word list: the main dictionary is the caller's.
pub trait Dictionary {
    fn contains(&self, word: &str) -> bool;
    fn suggest(&self, word: &str) -> Vec<String>;
}

/// *Utiliser le dictionnaire principal et le dictionnaire utilisateur* /
/// *Utiliser uniquement le dictionnaire principal* (§2.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DictionaryMode {
    #[default]
    MainAndUser,
    MainOnly,
}

impl DictionaryMode {
    /// The user dictionary [`check`] should consult.
    pub fn user(self, user: &UserDictionary) -> Option<&UserDictionary> {
        (self == Self::MainAndUser).then_some(user)
    }
}

/// Session state of the spell checker (not stored).
#[derive(Debug, Clone, Default)]
pub struct SpellSession {
    /// *Ignorer tout*: skipped by every later check of the session.
    pub ignored: HashSet<String>,
    /// *Bip sonore si orthographe douteuse* (🔸 its storage).
    pub beep: bool,
    pub mode: DictionaryMode,
}

/// Characters that do not split a word (§2.3).
fn joins(c: char) -> bool {
    matches!(c, '\'' | '\u{2019}' | '-' | '@' | '"')
}

/// The words of `text`, as byte ranges.
pub fn words(text: &str) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut start = None;
    for (i, c) in text.char_indices().chain([(text.len(), ' ')]) {
        match (c.is_alphanumeric() || joins(c), start) {
            (true, None) => start = Some(i),
            (false, Some(s)) => {
                if text[s..i].chars().any(char::is_alphabetic) {
                    out.push(s..i);
                }
                start = None;
            }
            _ => {}
        }
    }
    out
}

/// A layout text with its merge fields, variables and symbols (`<<…>>`,
/// `{{…}}`) blanked, every other byte in its place: 🔸 (LOC-03 v1.4 §5)
/// they are not checked, so a reference is never changed.
pub fn without_placeholders(text: &str) -> String {
    crate::merge::scan(text, |_, inner| Some(" ".repeat(inner.len() + 4)))
}

/// Where `word` stands as a whole word in a layout text, outside its
/// placeholders. 🔸 The same case only, as *Ignorer tout*.
pub fn occurrences(text: &str, word: &str) -> Vec<Range<usize>> {
    let mut v = words(&without_placeholders(text));
    v.retain(|r| &text[r.clone()] == word);
    v
}

/// Edit › Spelling › Correct Word… (LOC-03 §2.1: it needs a word in the
/// active field): the word of `text` at the byte range `sel`, the first
/// one the selection overlaps, or for an insertion point the word it is
/// in or touches.
pub fn word_at(text: &str, sel: Range<usize>) -> Option<Range<usize>> {
    words(text).into_iter().find(|w| {
        if sel.is_empty() {
            w.start <= sel.start && sel.start <= w.end
        } else {
            w.start < sel.end && sel.start < w.end
        }
    })
}

/// A questionable word.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Questionable {
    pub word: String,
    /// Byte range in the checked text.
    pub range: Range<usize>,
    /// Words checked up to and including this one.
    pub checked: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SpellReport {
    pub words_checked: usize,
    pub questionable: Vec<Questionable>,
}

/// Checks `text`: a word is questionable unless `main`, `user` (when given,
/// see [`DictionaryMode::user`]) or `ignored` has it.
pub fn check(
    text: &str,
    main: &dyn Dictionary,
    user: Option<&UserDictionary>,
    ignored: &HashSet<String>,
) -> SpellReport {
    let ws = words(text);
    let questionable = ws
        .iter()
        .enumerate()
        .filter_map(|(i, r)| {
            let w = &text[r.clone()];
            let known =
                main.contains(w) || user.is_some_and(|u| u.contains(w)) || ignored.contains(w);
            (!known).then(|| Questionable {
                word: w.to_string(),
                range: r.clone(),
                checked: i + 1,
            })
        })
        .collect();
    SpellReport {
        words_checked: ws.len(),
        questionable,
    }
}

/// The *Orthographe* dialog walking a [`SpellReport`] (§2.3).
#[derive(Debug, Clone)]
pub struct SpellCheck {
    report: SpellReport,
    /// Index of the current word; `questionable.len()` at the end.
    at: usize,
    shown: usize,
    /// Words ignored or saved during this walk: later occurrences are skipped.
    accepted: HashSet<String>,
}

impl SpellCheck {
    pub fn new(report: SpellReport) -> Self {
        let mut s = Self {
            report,
            at: 0,
            shown: 0,
            accepted: HashSet::new(),
        };
        s.settle();
        s
    }

    /// Skips accepted words, counts the one now shown.
    fn settle(&mut self) {
        while self
            .report
            .questionable
            .get(self.at)
            .is_some_and(|q| self.accepted.contains(&q.word))
        {
            self.at += 1;
        }
        if self.at < self.report.questionable.len() {
            self.shown += 1;
        }
    }

    /// *Mot :*, `None` at the end (box empty, *Remplacer* and *Ignorer
    /// tout* greyed).
    pub fn current(&self) -> Option<&Questionable> {
        self.report.questionable.get(self.at)
    }

    pub fn finished(&self) -> bool {
        self.current().is_none()
    }

    pub fn status(&self) -> &'static str {
        if self.finished() {
            STATUS_DONE
        } else {
            STATUS_QUESTIONABLE
        }
    }

    pub fn words_checked(&self) -> usize {
        self.current()
            .map_or(self.report.words_checked, |q| q.checked)
    }

    pub fn questionable_count(&self) -> usize {
        self.shown
    }

    pub fn checked_text(&self) -> String {
        checked_text(self.words_checked())
    }

    pub fn questionable_text(&self) -> String {
        questionable_text(self.shown)
    }

    fn accept(&mut self) -> Option<String> {
        let w = self.current()?.word.clone();
        self.accepted.insert(w.clone());
        self.at += 1;
        self.settle();
        Some(w)
    }

    /// *Ignorer tout*: the word is skipped for the rest of the session.
    pub fn ignore_all(&mut self, session: &mut SpellSession) {
        if let Some(w) = self.accept() {
            session.ignored.insert(w);
        }
    }

    /// *Remplacer*: moves past the current word, this occurrence only (a
    /// later one is shown again); returns it for the caller to replace
    /// its range by the *Mot :* box.
    pub fn replace(&mut self) -> Option<Questionable> {
        let q = self.current()?.clone();
        self.at += 1;
        self.settle();
        Some(q)
    }

    /// *Remplacer* in *Vérifier le modèle…* (v1.4 §2.1.3): every
    /// occurrence at once, so the later ones are skipped.
    pub fn replace_all(&mut self) -> Option<Questionable> {
        let q = self.current()?.clone();
        self.accept();
        Some(q)
    }

    /// *Enregistrer*: adds the word to the user dictionary and moves on.
    /// On a refused word nothing changes. The caller writes the file
    /// (FileMaker does it when the application quits).
    pub fn save(&mut self, user: &mut UserDictionary) -> Result<(), UprError> {
        if let Some(q) = self.current() {
            user.add_word(&q.word.clone())?;
            self.accept();
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UprError {
    /// The first line is not [`UPR_HEADER`].
    Header,
    /// Line `n` (from 1, after the header) is not `#word#…` CR LF.
    Line(usize),
    /// A character outside Windows-1252 (🔸 refused).
    NotCp1252(char),
    /// Empty, or holding `#`, CR or LF.
    BadWord,
}

impl std::fmt::Display for UprError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Header => write!(f, "not a user dictionary header"),
            Self::Line(n) => write!(f, "user dictionary line {n} is malformed"),
            Self::NotCp1252(c) => write!(f, "{c:?} is not in Windows-1252"),
            Self::BadWord => write!(f, "word refused"),
        }
    }
}

impl std::error::Error for UprError {}

/// `word` in Windows-1252, or the first character outside it.
pub fn encode_cp1252(word: &str) -> Result<Vec<u8>, UprError> {
    word.chars()
        .map(|c| {
            let u = u32::from(c);
            match CP1252.iter().position(|&x| u32::from(x) == u) {
                Some(i) => Ok(0x80 + i as u8),
                None if u < 0x80 || (0xA0..0x100).contains(&u) => Ok(u as u8),
                None => Err(UprError::NotCp1252(c)),
            }
        })
        .collect()
}

pub fn decode_cp1252(b: &[u8]) -> String {
    b.iter()
        .map(|&x| match x {
            0x80..=0x9F => char::from_u32(u32::from(CP1252[usize::from(x - 0x80)])).unwrap_or('?'),
            x => char::from(x),
        })
        .collect()
}

/// The order of the `.upr` file and of the dialog's list (§2.5, v1.1):
/// ASCII letters compared without their case, other bytes by value (so
/// the accented letters, `C0` and up, come last); two words differing only
/// by case put the lowercase one first.
///
/// 🔸 Folded to lowercase: the spec leaves open whether it is upper or
/// lower, which decides where `[` … `` ` `` fall.
pub fn upr_order(a: &[u8], b: &[u8]) -> Ordering {
    let fold = |w: &[u8]| -> Vec<u8> { w.to_ascii_lowercase() };
    // Lowercase first on ties: swapping the case makes it the smaller byte.
    let swap = |w: &[u8]| -> Vec<u8> {
        w.iter()
            .map(|c| match c {
                b'a'..=b'z' => c.to_ascii_uppercase(),
                b'A'..=b'Z' => c.to_ascii_lowercase(),
                _ => *c,
            })
            .collect()
    };
    fold(a).cmp(&fold(b)).then_with(|| swap(a).cmp(&swap(b)))
}

/// Where *Importer…* splits a line into words (§2.5.1): line ends,
/// spaces, commas, tabs and `_`; not hyphens.
fn import_separator(c: char) -> bool {
    matches!(c, '\r' | '\n' | ' ' | ',' | '\t' | '_')
}

/// 🔸 « A word in capitals only »: it has a letter and no lowercase one.
fn all_capitals(w: &str) -> bool {
    w.chars().any(char::is_alphabetic) && !w.chars().any(char::is_lowercase)
}

/// A `.upr` user dictionary: word bytes → the field after it (`0`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct UserDictionary {
    entries: BTreeMap<Vec<u8>, Vec<u8>>,
}

impl UserDictionary {
    pub fn parse(b: &[u8]) -> Result<Self, UprError> {
        let mut rest = b.strip_prefix(UPR_HEADER).ok_or(UprError::Header)?;
        let mut entries = BTreeMap::new();
        let mut n = 0;
        while !rest.is_empty() {
            n += 1;
            let end = rest
                .windows(2)
                .position(|w| w == b"\r\n")
                .ok_or(UprError::Line(n))?;
            let line = rest[..end].strip_prefix(b"#").ok_or(UprError::Line(n))?;
            let k = line
                .iter()
                .rposition(|&c| c == b'#')
                .filter(|&k| k > 0)
                .ok_or(UprError::Line(n))?;
            entries.insert(line[..k].to_vec(), line[k + 1..].to_vec());
            rest = &rest[end + 2..];
        }
        Ok(Self { entries })
    }

    /// The entries in [`upr_order`].
    fn sorted(&self) -> Vec<(&Vec<u8>, &Vec<u8>)> {
        let mut v: Vec<_> = self.entries.iter().collect();
        v.sort_by(|a, b| upr_order(a.0, b.0));
        v
    }

    /// The file's bytes, words in [`upr_order`].
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = UPR_HEADER.to_vec();
        for (w, tail) in self.sorted() {
            out.push(b'#');
            out.extend_from_slice(w);
            out.push(b'#');
            out.extend_from_slice(tail);
            out.extend_from_slice(b"\r\n");
        }
        out
    }

    /// The words, in file order (also the dialog's list).
    pub fn words(&self) -> Vec<String> {
        self.sorted()
            .into_iter()
            .map(|(w, _)| decode_cp1252(w))
            .collect()
    }

    /// *Exporter…* (§2.5.1): the words in list order, Windows-1252, each
    /// followed by CR LF (the last too); no header, no `#`.
    pub fn export(&self) -> Vec<u8> {
        let mut out = Vec::new();
        for (w, _) in self.sorted() {
            out.extend_from_slice(w);
            out.extend_from_slice(b"\r\n");
        }
        out
    }

    /// *Importer…* (§2.5.1): `file` read as Windows-1252, one byte per
    /// character (a UTF-8 byte-order mark sticks to the first word), cut
    /// at line ends (CR, LF, CR LF), spaces, commas, tabs and `_`, not at
    /// hyphens; digits kept. Skipped: empty pieces, words `main` knows,
    /// words in capitals only, words already listed (case variants are
    /// other words), and words a `.upr` line cannot hold. Returns the
    /// words added, in file order.
    pub fn import(&mut self, file: &[u8], main: &dyn Dictionary) -> Vec<String> {
        decode_cp1252(file)
            .split(import_separator)
            .filter(|w| !w.is_empty() && !main.contains(w) && !all_capitals(w))
            .filter(|w| self.add_word(w) == Ok(true))
            .map(str::to_string)
            .collect()
    }

    /// `Ok(false)` when already there.
    pub fn add_word(&mut self, word: &str) -> Result<bool, UprError> {
        if word.is_empty() || word.contains(['#', '\r', '\n']) {
            return Err(UprError::BadWord);
        }
        let w = encode_cp1252(word)?;
        if self.entries.contains_key(&w) {
            return Ok(false);
        }
        self.entries.insert(w, b"0".to_vec());
        Ok(true)
    }

    /// `false` when absent.
    pub fn remove_word(&mut self, word: &str) -> bool {
        encode_cp1252(word).is_ok_and(|w| self.entries.remove(&w).is_some())
    }
}

impl Dictionary for UserDictionary {
    fn contains(&self, word: &str) -> bool {
        encode_cp1252(word).is_ok_and(|w| self.entries.contains_key(&w))
    }

    fn suggest(&self, _: &str) -> Vec<String> {
        Vec::new()
    }
}

/// A main dictionary from a plain word list supplied at run time (one
/// word per line, UTF-8; `#` lines are comments). BaseCraft ships none.
///
/// 🔸 Not observed, chosen here: a capitalised word is known when its
/// lower-case form is; suggestions are the list's words one edit away
/// (insert, delete, replace, swap), the capital kept, at most 8.
#[derive(Debug, Clone, Default)]
pub struct WordList {
    words: HashSet<String>,
}

impl WordList {
    pub fn parse(text: &str) -> Self {
        let words = text
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .map(str::to_string)
            .collect();
        Self { words }
    }

    pub fn len(&self) -> usize {
        self.words.len()
    }

    pub fn is_empty(&self) -> bool {
        self.words.is_empty()
    }
}

/// Whether `a` and `b` are at most one edit apart (a swap counts as one).
fn one_edit(a: &[char], b: &[char]) -> bool {
    let (p, mut i) = (a.len().min(b.len()), 0);
    while i < p && a[i] == b[i] {
        i += 1;
    }
    let (ra, rb) = (&a[i..], &b[i..]);
    match (ra.len(), rb.len()) {
        (x, y) if x == y => {
            x <= 1 || ra[1..] == rb[1..] || (ra[0] == rb[1] && ra[1] == rb[0] && ra[2..] == rb[2..])
        }
        (x, y) if x == y + 1 => ra[1..] == *rb,
        (x, y) if y == x + 1 => rb[1..] == *ra,
        _ => false,
    }
}

impl Dictionary for WordList {
    fn contains(&self, word: &str) -> bool {
        self.words.contains(word) || self.words.contains(&word.to_lowercase())
    }

    fn suggest(&self, word: &str) -> Vec<String> {
        let w: Vec<char> = word.to_lowercase().chars().collect();
        let capital = word.chars().next().is_some_and(char::is_uppercase);
        let mut out: Vec<String> = self
            .words
            .iter()
            .filter(|c| c.chars().count().abs_diff(w.len()) <= 1)
            .filter(|c| one_edit(&w, &c.to_lowercase().chars().collect::<Vec<_>>()))
            .map(|c| {
                let mut ch = c.chars();
                match (capital, ch.next()) {
                    (true, Some(f)) => f.to_uppercase().chain(ch).collect(),
                    _ => c.clone(),
                }
            })
            .filter(|c| c != word)
            .collect();
        out.sort();
        out.dedup();
        out.truncate(8);
        out
    }
}

#[cfg(test)]
mod word_list_tests {
    use super::*;

    /// Correct Word…'s word: at, inside or touching the insertion point,
    /// or the first the selection overlaps; none in spaces or digits.
    #[test]
    fn correct_word_target() {
        let t = "Jean o'neil  42 e-mail";
        assert_eq!(word_at(t, 0..0), Some(0..4));
        assert_eq!(word_at(t, 2..2), Some(0..4));
        assert_eq!(word_at(t, 4..4), Some(0..4));
        assert_eq!(word_at(t, 7..7), Some(5..11));
        assert_eq!(word_at(t, 12..12), None);
        assert_eq!(word_at(t, 13..15), None);
        assert_eq!(word_at(t, 3..8), Some(0..4));
        assert_eq!(word_at(t, 11..22), Some(16..22));
        assert_eq!(word_at("", 0..0), None);
    }

    /// LOC-03 v1.1 S09–S13 (§2.5, §2.5.1): the `.upr` order, *Exporter…*
    /// and three *Importer…* files, in the order of the test session.
    #[test]
    fn upr_import_export() {
        // S09: a new dictionary is the 47-byte header only.
        let mut d = UserDictionary::default();
        assert_eq!(d.to_bytes(), UPR_HEADER);
        assert_eq!(UPR_HEADER.len(), 47);
        // S10: Exporter…: list order, Windows-1252, CR LF after each word.
        for w in ["zqxalpha", "Zqxbeta", "Élanzqé", "zqx-gamma"] {
            assert_eq!(d.add_word(w), Ok(true));
        }
        let s10 = [
            0x7A, 0x71, 0x78, 0x2D, 0x67, 0x61, 0x6D, 0x6D, 0x61, 0x0D, 0x0A, 0x7A, 0x71, 0x78,
            0x61, 0x6C, 0x70, 0x68, 0x61, 0x0D, 0x0A, 0x5A, 0x71, 0x78, 0x62, 0x65, 0x74, 0x61,
            0x0D, 0x0A, 0xC9, 0x6C, 0x61, 0x6E, 0x7A, 0x71, 0xE9, 0x0D, 0x0A,
        ];
        assert_eq!(d.export(), s10);
        let main = WordList::parse("maison\nepsilon\n");
        // S11: a Windows-1252 file; the last word has no line end.
        let s11 = b"zqxdelta\r\nzqx epsilon\r\nzqxeta,zqxtheta\r\nzqxiota\tzqxkappa\r\n\r\n\
                    zqxalpha\r\nZQXALPHA\r\n  zqxmu  \r\nzqx123\r\nzqxlambda";
        assert_eq!(
            d.import(s11, &main),
            [
                "zqxdelta",
                "zqx",
                "zqxeta",
                "zqxtheta",
                "zqxiota",
                "zqxkappa",
                "zqxmu",
                "zqx123",
                "zqxlambda"
            ]
        );
        // S12: UTF-8 with a BOM is not decoded; CR, LF and CR LF end words.
        let s12 = [
            0xEF, 0xBB, 0xBF, 0xC3, 0x9C, b'n', b'z', b'q', b'x', 0x0D, 0x0A, 0xC3, 0xA7, b'z',
            b'q', b'x', 0x0A, b'z', b'q', b'x', b'n', b'u', 0x0D, b'z', b'q', b'x', b'x', b'i',
            0x0D, 0x0A,
        ];
        assert_eq!(
            d.import(&s12, &main),
            ["ï»¿Ãœnzqx", "Ã§zqx", "zqxnu", "zqxxi"]
        );
        // S13: a case variant is another word; `_` splits.
        assert_eq!(
            d.import(
                b"maison\r\nzqxomega\r\nepsilon\r\nzqxbeta\r\nzqx_under\r\n",
                &main
            ),
            ["zqxomega", "zqxbeta", "under"]
        );
        // §2.5 v1.1: case-insensitive, lowercase first, accented last.
        let words = d.words();
        assert_eq!(
            words[..8],
            [
                "under",
                "zqx",
                "zqx-gamma",
                "zqx123",
                "zqxalpha",
                "zqxbeta",
                "Zqxbeta",
                "zqxdelta"
            ]
        );
        assert_eq!(words[words.len() - 3..], ["Ã§zqx", "Élanzqé", "ï»¿Ãœnzqx"]);
        // The file and the export follow the same order.
        let back = UserDictionary::parse(&d.to_bytes()).unwrap_or_default();
        assert_eq!(back.words(), words);
    }

    #[test]
    fn word_list() {
        let l = WordList::parse("# test\nhome\nab\nstrate\nstrass\nchat\n");
        assert_eq!(l.len(), 5);
        assert!(l.contains("Chat") && !l.contains("chien"));
        assert_eq!(l.suggest("@home"), ["home"]);
        assert_eq!(l.suggest("a\"b"), ["ab"]);
        assert_eq!(l.suggest("Strase"), ["Strass", "Strate"]);
        assert_eq!(l.suggest("hcat"), ["chat"]);
        let r = check("o'neil chat Dupont", &l, None, &HashSet::new());
        let mut c = SpellCheck::new(r);
        assert_eq!(c.replace().map(|q| q.word), Some("o'neil".into()));
        assert_eq!(c.current().map(|q| q.word.as_str()), Some("Dupont"));
    }
}
