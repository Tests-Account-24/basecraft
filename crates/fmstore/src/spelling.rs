//! LOC-03 v1.0: the spell checker.
//!
//! - [`UserDictionary`]: the `.upr` user dictionary (§2.5), read and written
//!   byte for byte: a fixed header line, then `#word#0` CR LF lines in
//!   Windows-1252, sorted by byte value. The `0` (🔸) is kept as read.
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

    /// The file's bytes, words sorted by byte value.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = UPR_HEADER.to_vec();
        for (w, tail) in &self.entries {
            out.push(b'#');
            out.extend_from_slice(w);
            out.push(b'#');
            out.extend_from_slice(tail);
            out.extend_from_slice(b"\r\n");
        }
        out
    }

    /// The words, in file order.
    pub fn words(&self) -> Vec<String> {
        self.entries.keys().map(|w| decode_cp1252(w)).collect()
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
