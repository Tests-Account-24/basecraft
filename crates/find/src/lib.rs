//! FND-01 v1.3: find requests over an abstract record source, FND-02
//! v1.0 number, date, time and timestamp criteria ([`FindError::code`]
//! gives a script's 400 / 401), FND-03
//! v1.1 related fields ([`FindContext`]), FND-04 record sorts and FND-05
//! found sets ([`sort`], [`sort::FoundSet`]), FND-06 summary fields
//! ([`summary`]), FND-07 Quick Find ([`quick_find`]).
//!
//! - [`Table`]: the records (creation order), each field's type and index
//!   language, and each value as its stored text (STO-04), read with the
//!   file locale. [`MemTable`] is an in-memory table.
//! - [`find`]: runs the requests (§2.6) on the whole table, or constrains
//!   or extends a found set (§2.7). The alerts are [`FindError`]s.
//! - Text criteria compare **word keys** (REC-03a §2.4, REC-03c through
//!   `fmcollate`); number, date, time and timestamp criteria compare
//!   values (CAL-02, CAL-15).
//! - Related fields (`occurrence::field`, FND-03) go through a
//!   [`FindContext`]: a parent is found when one of its related records
//!   meets every criterion of the request on that occurrence.
//! - A criterion on a global field ([`Table::global`], REC-02 §2.6) does
//!   not count: a request left with no other criterion is alert R.
//! - Unstored calculations are fields whose [`Table::value`] the caller
//!   computes on the fly (FND-03 §2.6): they find like stored ones.

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::fmt;

pub mod quick;
pub mod sort;
pub mod summary;

pub use quick::quick_find;

use cal02::Number;
use cal15::{Ctx, cal, text as dt};
pub use fmcollate::Language;
use fmcollate::words;
use fmlocale::{DateOrder, LocaleElements};

/// A record id. [`Table::records`] gives the creation order.
pub type RecordId = u64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldType {
    Text,
    Number,
    Date,
    Time,
    Timestamp,
}

/// An abstract record source.
pub trait Table {
    /// Every record id, in creation order.
    fn records(&self) -> Vec<RecordId>;
    /// The type and index language of a field, `None` if there is none.
    fn field(&self, name: &str) -> Option<(FieldType, Language)>;
    /// The stored text of a field ("" when empty); repetition 1 of a
    /// repeating field.
    fn value(&self, record: RecordId, field: &str) -> String;
    /// The file locale (LOC-01).
    fn locale(&self) -> &'static LocaleElements;
    /// Whether the field has global storage (REC-02): a criterion on it
    /// is ignored (§2.6).
    fn global(&self, _name: &str) -> bool {
        false
    }
    /// The number of repetitions of a field (1 by default).
    fn repetitions(&self, _field: &str) -> usize {
        1
    }
    /// Repetition `rep` (1-based) of a field: [`Table::value`] for 1,
    /// empty beyond by default.
    fn repetition(&self, record: RecordId, field: &str, rep: usize) -> String {
        if rep == 1 {
            self.value(record, field)
        } else {
            String::new()
        }
    }
}

/// An in-memory [`Table`].
pub struct MemTable {
    locale: &'static LocaleElements,
    fields: HashMap<String, (FieldType, Language)>,
    rows: Vec<(RecordId, HashMap<String, String>)>,
    globals: HashSet<String>,
    reps: HashMap<String, usize>,
}

impl MemTable {
    pub fn new(locale: &'static LocaleElements) -> Self {
        MemTable {
            locale,
            fields: HashMap::new(),
            rows: Vec::new(),
            globals: HashSet::new(),
            reps: HashMap::new(),
        }
    }

    pub fn add_field(&mut self, name: &str, ty: FieldType, lang: Language) {
        self.fields.insert(name.to_string(), (ty, lang));
    }

    /// Marks field `name` global ([`Table::global`]).
    pub fn set_global(&mut self, name: &str) {
        self.globals.insert(name.to_string());
    }

    /// Gives field `name` `n` repetitions; repetition r ≥ 2 is the value
    /// set under `name[r]`.
    pub fn set_repetitions(&mut self, name: &str, n: usize) {
        self.reps.insert(name.to_string(), n);
    }

    /// Sets a field of a record (a record that does not exist is ignored).
    pub fn set(&mut self, id: RecordId, field: &str, value: &str) {
        if let Some((_, v)) = self.rows.iter_mut().find(|(r, _)| *r == id) {
            v.insert(field.to_string(), value.to_string());
        }
    }

    /// Appends a record; fields left out are empty.
    pub fn add_record(&mut self, id: RecordId, values: &[(&str, &str)]) {
        let values = values
            .iter()
            .map(|(f, v)| (f.to_string(), v.to_string()))
            .collect();
        self.rows.push((id, values));
    }
}

impl Table for MemTable {
    fn records(&self) -> Vec<RecordId> {
        self.rows.iter().map(|(id, _)| *id).collect()
    }
    fn field(&self, name: &str) -> Option<(FieldType, Language)> {
        self.fields.get(name).copied()
    }
    fn value(&self, record: RecordId, field: &str) -> String {
        self.rows
            .iter()
            .find(|(id, _)| *id == record)
            .and_then(|(_, v)| v.get(field).cloned())
            .unwrap_or_default()
    }
    fn locale(&self) -> &'static LocaleElements {
        self.locale
    }
    fn global(&self, name: &str) -> bool {
        self.globals.contains(name)
    }
    fn repetitions(&self, field: &str) -> usize {
        self.reps.get(field).copied().unwrap_or(1)
    }
    fn repetition(&self, record: RecordId, field: &str, rep: usize) -> String {
        match rep {
            1 => self.value(record, field),
            r => self.value(record, &format!("{field}[{r}]")),
        }
    }
}

/// One find request: criteria (field name, criterion text), combined with
/// AND. Empty criteria are ignored.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Request {
    /// An omit request (*Ignorer*).
    pub omit: bool,
    pub criteria: Vec<(String, String)>,
}

/// What the requests apply to (§2.7).
#[derive(Debug, Clone, Copy)]
pub enum Scope<'a> {
    /// A new find on the whole table.
    New,
    /// *Restreindre*: the records of this found set that match.
    Constrain(&'a [RecordId]),
    /// *Développer*: this found set plus the matching records.
    Extend(&'a [RecordId]),
}

/// The alerts of §2.8, and what FND-01 does not cover.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FindError {
    /// Alert A (401): no record matches. The caller keeps its found set.
    NoRecords,
    /// Alert R (400): a request has no criterion.
    EmptyRequest,
    /// Alert V: a date criterion is not a valid date, found before the find.
    InvalidDate {
        field: String,
    },
    /// Alert T: a time criterion is not a valid time (`20:00 PM`).
    InvalidTime {
        field: String,
    },
    /// Alert N: a date criterion with a wildcard in part of a date part
    /// (`*2020`, `1*`). The caller answers *Rétablir la rubrique*.
    NonConforming {
        field: String,
    },
    UnknownField(String),
}

impl fmt::Display for FindError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FindError::NoRecords => {
                f.write_str("Aucun enregistrement ne correspond à ces critères de recherche.")
            }
            FindError::EmptyRequest => f.write_str(
                "Les critères de recherche fournis ne sont pas valides. \
                 Entrer une demande valide avant de poursuivre.",
            ),
            FindError::InvalidDate { field } => write!(
                f,
                "{field}: la valeur de cette rubrique doit être une date valable \
                 comprise entre l'an 1 et l'an 4000"
            ),
            FindError::InvalidTime { field } => write!(
                f,
                "{field}: la valeur de cette rubrique doit être une heure valable                  (exprimée en heures, heures et minutes ou heures, minutes et                  secondes) au format \"23:09:03\"."
            ),
            FindError::NonConforming { field } => write!(
                f,
                "{field}: cette rubrique contient un critère de recherche non                  conforme. Acceptez-vous cette valeur non conforme ?"
            ),
            FindError::UnknownField(n) => write!(f, "no field {n}"),
        }
    }
}

impl FindError {
    /// `Get ( LastError )` after a scripted find (FND-02 §2.1): 401 when
    /// the find ran and found nothing, 400 when a criterion was refused
    /// (the request stayed empty), 102 for a missing field.
    pub fn code(&self) -> u16 {
        match self {
            FindError::NoRecords => 401,
            FindError::UnknownField(_) => 102,
            _ => 400,
        }
    }

    /// Whether the previous found set stays: everything but 401, whose
    /// find ran and leaves an empty found set to a script.
    pub fn keeps_found_set(&self) -> bool {
        *self != FindError::NoRecords
    }
}

impl std::error::Error for FindError {}

/// What a find needs beyond the table: related occurrences (FND-03).
pub trait FindContext {
    /// The table of `occurrence` (its fields, values and every record),
    /// `None` when there is no such occurrence.
    fn occurrence(&self, _occurrence: &str) -> Option<&dyn Table> {
        None
    }
    /// The related records of `record` through `occurrence` (SCH-04 §2.4).
    fn related(&self, _record: RecordId, _occurrence: &str) -> Vec<RecordId> {
        Vec::new()
    }
}

/// No related occurrences.
impl FindContext for () {}

/// Runs `requests` (§2.6, §2.7) without related fields; see
/// [`find_related`].
pub fn find<T: Table + ?Sized>(
    table: &T,
    requests: &[Request],
    scope: Scope<'_>,
    today: i64,
) -> Result<Vec<RecordId>, FindError> {
    find_related(table, &(), requests, scope, today)
}

/// A compiled criterion: its field, type, language and test.
type Compiled<'a> = (&'a str, FieldType, Language, Crit);

/// Runs `requests` (§2.6, §2.7). `today` is the day serial of `//`
/// (CAL-15 §2.1); its year also completes two-digit and missing years.
/// The found set comes back in creation order.
///
/// A criterion on `occurrence::field` (FND-03) holds for a record when
/// one of its related records meets it. The criteria of one request on
/// the same occurrence must be met by **the same** related record; each
/// occurrence is met on its own (🔸 FND-03 §2.2), and with the record's
/// own criteria they combine with AND. A record without related records
/// meets no related criterion, not even `=`. `!` looks for duplicates
/// over every record of the occurrence's table.
pub fn find_related<T: Table + ?Sized>(
    table: &T,
    ctx: &dyn FindContext,
    requests: &[Request],
    scope: Scope<'_>,
    today: i64,
) -> Result<Vec<RecordId>, FindError> {
    let env = Env::new(table, today);
    // Every criterion is checked before the find runs (alert V).
    let mut compiled = Vec::new();
    for r in requests {
        let mut own: Vec<Compiled> = Vec::new();
        // (occurrence, its table, its criteria), in order of appearance.
        let mut related: Vec<(&str, &dyn Table, Vec<Compiled>)> = Vec::new();
        for (field, text) in &r.criteria {
            if text.trim().is_empty() {
                continue;
            }
            let unknown = || FindError::UnknownField(field.clone());
            match field.split_once("::") {
                Some((occ, f)) => {
                    let t = ctx.occurrence(occ).ok_or_else(unknown)?;
                    let (ty, lang) = t.field(f).ok_or_else(unknown)?;
                    if t.global(f) {
                        continue;
                    }
                    let crit = env.compile(t, f, ty, lang, text)?;
                    match related.iter_mut().find(|g| g.0 == occ) {
                        Some(g) => g.2.push((f, ty, lang, crit)),
                        None => related.push((occ, t, vec![(f, ty, lang, crit)])),
                    }
                }
                None => {
                    let (ty, lang) = table.field(field).ok_or_else(unknown)?;
                    if table.global(field) {
                        continue;
                    }
                    let crit = env.compile(table, field, ty, lang, text)?;
                    own.push((field.as_str(), ty, lang, crit));
                }
            }
        }
        if own.is_empty() && related.is_empty() {
            return Err(FindError::EmptyRequest);
        }
        compiled.push((r.omit, own, related));
    }
    let all = table.records();
    let mut found: HashSet<RecordId> = match compiled.first() {
        Some((true, ..)) => all.iter().copied().collect(),
        _ => HashSet::new(),
    };
    for (omit, own, related) in &compiled {
        for &id in &all {
            let hit = own.iter().all(|c| env.meets(table, c, id))
                && related.iter().all(|(occ, t, crits)| {
                    ctx.related(id, occ)
                        .into_iter()
                        .any(|child| crits.iter().all(|c| env.meets(*t, c, child)))
                });
            if hit && *omit {
                found.remove(&id);
            } else if hit {
                found.insert(id);
            }
        }
    }
    match scope {
        Scope::New => {}
        Scope::Constrain(cur) => {
            let cur: HashSet<_> = cur.iter().collect();
            found.retain(|id| cur.contains(id));
        }
        Scope::Extend(cur) => found.extend(cur),
    }
    let out: Vec<RecordId> = all.into_iter().filter(|id| found.contains(id)).collect();
    if out.is_empty() {
        Err(FindError::NoRecords)
    } else {
        Ok(out)
    }
}

// ------------------------------------------------------------ criteria

/// A criterion element: a literal character (escaped or not) or a
/// wildcard (`*`, `@`, `#`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Elem {
    Ch(char),
    Star,
    One,
    Digit,
}

/// How criterion words meet field words.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// No operator: each word starts a field word.
    Prefix,
    /// `=`: whole words.
    Word,
    /// `==`: the whole field, by its value key.
    Field,
}

#[derive(Debug, Clone)]
enum Term {
    Word(Vec<Elem>),
    /// `"…"`, or `*"…"` (anywhere) when the flag is set; also what is typed
    /// between two spaces when it holds punctuation that is not part of a
    /// word (`a-b`, `-3`, `100%`).
    Phrase(Phrase, bool),
}

/// Words in a row and what stands before, between and after them (keys,
/// one more than the words), which the field holds too: `a-b` finds
/// neither `a b` nor `a:b` (seen in FileMaker 26).
#[derive(Debug, Clone)]
struct Phrase {
    words: Vec<Vec<Elem>>,
    gaps: Vec<Vec<u8>>,
    /// All of it, when it holds a wildcard ([`wild_piece`]).
    wild: Option<Vec<Elem>>,
}

#[derive(Debug, Clone)]
struct TextCrit {
    mode: Mode,
    terms: Vec<Term>,
    /// `==` without wildcards: the criterion text, quotes removed.
    literal: Option<String>,
    /// `==` with wildcards: the whole criterion, quotes removed.
    pattern: Option<Vec<Elem>>,
}

/// A comparable value: a number, a day serial or microseconds, a key.
#[derive(Debug, Clone)]
enum Scalar {
    Num(Number),
    Int(i128),
    Key(Vec<u8>),
}

impl Scalar {
    fn cmp(&self, o: &Scalar) -> Ordering {
        match (self, o) {
            (Scalar::Num(a), Scalar::Num(b)) => a.compare(b),
            (Scalar::Int(a), Scalar::Int(b)) => a.cmp(b),
            (Scalar::Key(a), Scalar::Key(b)) => a.cmp(b),
            _ => Ordering::Equal,
        }
    }
}

/// `[lo, hi]` inclusive (open sides `None`), `< x` or `> x`.
#[derive(Debug, Clone)]
enum Cond {
    In(Option<Scalar>, Option<Scalar>),
    Lt(Scalar),
    Gt(Scalar),
}

impl Cond {
    fn holds(&self, v: &Scalar) -> bool {
        match self {
            Cond::In(lo, hi) => {
                lo.as_ref().is_none_or(|lo| v.cmp(lo).is_ge())
                    && hi.as_ref().is_none_or(|hi| v.cmp(hi).is_le())
            }
            Cond::Lt(x) => v.cmp(x).is_lt(),
            Cond::Gt(x) => v.cmp(x).is_gt(),
        }
    }
}

#[derive(Debug, Clone)]
enum Crit {
    Nothing,
    /// `=` alone.
    Blank,
    /// `==` alone.
    Empty,
    /// `*` alone.
    NonEmpty,
    /// `?`: a stored text that is not a value of the field type.
    Invalid,
    /// `!`: the records found beforehand.
    Ids(HashSet<RecordId>),
    Text(TextCrit),
    /// One line of the stored text, whole.
    Line(Vec<u8>),
    /// Text comparisons: one word satisfies the condition.
    AnyWord(Cond),
    /// The typed value satisfies the condition.
    Cond(Cond),
    /// A wildcard pattern on the whole stored text.
    Pattern(Vec<Elem>),
    /// Date wildcards (§2.4) and ranges in braces: day, month, year, from
    /// and to, [`ANY`] for `*`.
    DateParts([(i64, i64); 3]),
    /// Time wildcards (FND-02 §2.4) and ranges in braces: hour, minute,
    /// second, [`ANY`] for `*` or a missing part. On a timestamp its time.
    TimeParts([(i64, i64); 3]),
    /// A day of the week, 1 = Sunday (FND-02 §2.3, `lundi`).
    Weekday(i64),
    /// The time of day of a timestamp (FND-02 §2.5, `2020 08:30`).
    TimeOfDay(Cond),
    All(Vec<Crit>),
}

#[derive(Debug, Clone, Copy)]
enum Op {
    Lt,
    Le,
    Gt,
    Ge,
}

fn split_op(s: &str) -> Option<(Op, &str)> {
    [
        ("<=", Op::Le),
        ("≤", Op::Le),
        (">=", Op::Ge),
        ("≥", Op::Ge),
        ("<", Op::Lt),
        (">", Op::Gt),
    ]
    .into_iter()
    .find_map(|(p, op)| s.strip_prefix(p).map(|r| (op, r.trim())))
}

/// `a...b`, `a..b`, and the open forms `..b`, `a...`; also with the one
/// character `…` the operators' menu inserts (APP-10 §2.7). In a text field, a
/// range sign between quotes or after `\` is text (FND-D1 R4, R7a).
fn split_range(s: &str, text: bool) -> Option<(&str, &str)> {
    let mut quoted = false;
    let mut from = 0;
    while let Some(c) = s[from..].chars().next() {
        let rest = &s[from..];
        match c {
            '"' if text => quoted = !quoted,
            '\\' if text => {
                let after = &rest[1..];
                let dots = after.len() - after.trim_start_matches('.').len();
                from += 1 + dots.max(after.chars().next().map_or(0, char::len_utf8));
                continue;
            }
            _ if quoted => {}
            _ => {
                let sign = ["...", "..", "\u{2026}"].into_iter();
                if let Some(after) = sign.into_iter().find_map(|x| rest.strip_prefix(x)) {
                    return Some((s[..from].trim(), after.trim()));
                }
            }
        }
        from += c.len_utf8();
    }
    None
}

/// A part of a date or a time that can be anything.
const ANY: (i64, i64) = (i64::MIN, i64::MAX);

/// The numbers a part of a date or a time goes from and to, each with its
/// count of digits: `5` is both, `{1...5}` a range, either end of which may
/// be left out. `*` and `{...}` have none. `None` for anything else, and for
/// a space in the braces.
type Ends = [Option<(usize, i64)>; 2];

fn ends(part: &str) -> Option<Ends> {
    let number = |s: &str| {
        let digits = !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
        digits.then(|| Some((s.len(), s.parse().ok()?))).flatten()
    };
    if part == "*" {
        return Some([None; 2]);
    }
    let Some(range) = part.strip_prefix('{').and_then(|p| p.strip_suffix('}')) else {
        return number(part).map(|n| [Some(n); 2]);
    };
    if range.contains(char::is_whitespace) {
        return None;
    }
    let (from, to) = split_range(range, false)?;
    let end = |s: &str| match s {
        "" => Some(None),
        s => number(s).map(Some),
    };
    Some([end(from)?, end(to)?])
}

/// What a part goes from and to, [`ANY`] where it has no number.
fn span(ends: Ends) -> (i64, i64) {
    let [from, to] = ends.map(|n| n.map(|n| n.1));
    (from.unwrap_or(ANY.0), to.unwrap_or(ANY.1))
}

/// The same for a part whose numbers have two digits at most and can only
/// be between `min` and `max`.
fn within(ends: Ends, min: i64, max: i64) -> Result<(i64, i64), ()> {
    let good = |n: &(usize, i64)| n.0 <= 2 && (min..=max).contains(&n.1);
    let all = ends.iter().flatten().all(good);
    all.then(|| span(ends)).ok_or(())
}

/// Whether a part of a date is a year by itself: a number of four digits.
fn is_year(ends: Ends) -> bool {
    ends.iter().flatten().any(|n| n.0 == 4)
}

/// Whether each character of a criterion, one after the other, is outside
/// `{…}`, whose points separate nothing else.
fn outside_braces() -> impl FnMut(char) -> bool {
    let mut inside = false;
    move |c| {
        let was = inside;
        inside = c == '{' || inside && c != '}';
        !was && !inside
    }
}

/// The elements of a criterion, `\` escaping the next character.
fn elems(s: &str) -> Vec<Elem> {
    let mut out = Vec::new();
    let mut it = s.chars();
    while let Some(c) = it.next() {
        out.push(match c {
            '\\' => match it.next() {
                Some(n) => Elem::Ch(n),
                None => break,
            },
            '*' => Elem::Star,
            '@' => Elem::One,
            '#' => Elem::Digit,
            c => Elem::Ch(c),
        });
    }
    out
}

fn literal(p: &[Elem]) -> Option<String> {
    p.iter()
        .map(|e| match e {
            Elem::Ch(c) => Some(*c),
            _ => None,
        })
        .collect()
}

// ---------------------------------------------------------------- words

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Class {
    Word(words::Class),
    /// Goes with what is before it.
    Mark,
    /// The wildcards `*` and `@`: a letter of any script.
    Wild,
    Space,
    Punct(char),
}

fn class_of(c: char) -> Class {
    if c.is_whitespace() {
        Class::Space
    } else if words::is_mark(c) {
        Class::Mark
    } else {
        words::class(c).map_or(Class::Punct(c), Class::Word)
    }
}

fn elem_class(e: &Elem) -> Class {
    match e {
        Elem::Ch(c) => class_of(*c),
        Elem::Digit => Class::Word(words::Class::Digit),
        Elem::Star | Elem::One => Class::Wild,
    }
}

/// The word ranges (REC-03a §2.4). *Unicode* splits on spaces only. In the
/// weighted languages a word is what `WordCount` counts
/// (`cal01::words`), as FileMaker 26's indexes and finds show:
/// letters and digits, `,` `:` `/` `-` between digits, `.` between letters,
/// and, but in French, `.` between digits and an apostrophe between
/// letters; every other character separates, and so does a change of
/// script (`日本語の` is two words).
fn word_ranges(classes: &[Class], lang: Language) -> Vec<std::ops::Range<usize>> {
    let letter = |c: Class| match c {
        Class::Word(c) => Some(c),
        Class::Mark | Class::Wild => Some(words::Class::Letter),
        Class::Space | Class::Punct(_) => None,
    };
    let mut out: Vec<std::ops::Range<usize>> = Vec::new();
    // The class of the last character of the current word.
    let mut last = None;
    for (i, &c) in classes.iter().enumerate() {
        let now = match c {
            Class::Space => None,
            Class::Punct(_) if !lang.weighted() => Some(Class::Wild),
            Class::Punct(p) => last.filter(|&a| {
                let next = classes.get(i + 1).copied().and_then(letter);
                let around = letter(a).zip(next);
                around.is_some_and(|(a, b)| words::joiner(a, p, b, lang == Language::French))
            }),
            Class::Mark => last.or(Some(c)),
            c => Some(c),
        };
        if now.is_some() {
            let cut = match (last, now) {
                (Some(Class::Word(a)), Some(Class::Word(b))) => {
                    lang.weighted() && words::script(a) != words::script(b)
                }
                (last, _) => last.is_none(),
            };
            match out.last_mut() {
                Some(w) if !cut => w.end = i + 1,
                _ => out.push(i..i + 1),
            }
        }
        last = now;
    }
    out
}

/// A field word: its characters and its key.
struct FWord {
    chars: Vec<char>,
    key: Vec<u8>,
}

/// The characters keys see: NFC in the weighted languages.
fn chars_of(text: &str, lang: Language) -> Vec<char> {
    if lang.weighted() {
        fmcollate::compose(text)
    } else {
        text.chars().collect()
    }
}

/// The keys of what `ranges` leave: before, between and after the words.
fn gaps(
    ranges: &[std::ops::Range<usize>],
    len: usize,
    text: impl Fn(std::ops::Range<usize>) -> String,
    lang: Language,
) -> Vec<Vec<u8>> {
    let starts = ranges.iter().map(|r| r.start).chain([len]);
    let ends = [0].into_iter().chain(ranges.iter().map(|r| r.end));
    ends.zip(starts)
        .map(|(a, b)| key(lang, &text(a..b)))
        .collect()
}

fn field_words(text: &str, lang: Language) -> Vec<FWord> {
    field_parts(text, lang).0
}

/// The field's words and its [`gaps`].
fn field_parts(text: &str, lang: Language) -> (Vec<FWord>, Vec<Vec<u8>>) {
    let chars = chars_of(text, lang);
    let classes: Vec<Class> = chars.iter().map(|&c| class_of(c)).collect();
    let ranges = word_ranges(&classes, lang);
    let gaps = gaps(&ranges, chars.len(), |r| chars[r].iter().collect(), lang);
    let words = ranges
        .into_iter()
        .map(|r| {
            let chars = chars[r].to_vec();
            let key = key(lang, &chars.iter().collect::<String>());
            FWord { chars, key }
        })
        .collect();
    (words, gaps)
}

/// The index key without its `01` prefix; *Par défaut* keeps its primary
/// weights only (finds ignore its accents, FND-01 §2.2). A character the
/// tables do not cover falls back to the *Unicode* key.
fn key(lang: Language, s: &str) -> Vec<u8> {
    let k = fmcollate::index_key(lang, s)
        .or_else(|_| fmcollate::index_key(Language::Unicode, s))
        .ok()
        .flatten()
        .unwrap_or_default();
    let mut k = k.get(1..).unwrap_or_default().to_vec();
    if lang == Language::Default
        && let Some(i) = k.chunks(2).position(|u| u == [0, 0])
    {
        k.truncate(2 * i);
    }
    k
}

fn word_match(p: &[Elem], w: &FWord, lang: Language, whole: bool) -> bool {
    match literal(p) {
        Some(s) => {
            let k = key(lang, &s);
            if whole {
                w.key == k
            } else {
                w.key.starts_with(&k)
            }
        }
        // A pattern with wildcards matches a whole word (`##` finds `12`,
        // not `123abc`; `*pont` not `Dupontel`).
        None => wild(p, &w.chars, lang),
    }
}

/// `p` matches all of `w`; literal runs compare by key.
fn wild(mut p: &[Elem], w: &[char], lang: Language) -> bool {
    // The places in `w` the elements read so far can end at.
    let mut at = vec![false; w.len() + 1];
    at[0] = true;
    while let Some(e) = p.first() {
        let mut next = vec![false; w.len() + 1];
        let mut n = 1;
        let ends = (0..at.len()).filter(|&i| at[i]);
        match e {
            Elem::Star => ends.take(1).for_each(|i| next[i..].fill(true)),
            Elem::One => ends
                .filter(|&i| i < w.len())
                .for_each(|i| next[i + 1] = true),
            Elem::Digit => ends
                .filter(|&i| w.get(i).is_some_and(|c| c.is_numeric()))
                .for_each(|i| next[i + 1] = true),
            Elem::Ch(_) => {
                n = p.iter().take_while(|e| matches!(e, Elem::Ch(_))).count();
                let k = key(lang, &literal(&p[..n]).unwrap_or_default());
                for i in ends {
                    for j in i..=w.len() {
                        next[j] |= key(lang, &w[i..j].iter().collect::<String>()) == k;
                    }
                }
            }
        }
        (at, p) = (next, &p[n..]);
    }
    at[w.len()]
}

/// `p`, words and punctuation with a wildcard (`a-*`), somewhere in `text`:
/// no space inside, and no word cut at either end. `*` and `@` take
/// punctuation too: `a-*` finds `a--b` (seen in FileMaker 26). But the
/// hyphen of a leading `*-` before a digit or a `*` is one inside a word:
/// `*-22` finds `06-01-22`, neither `a-22` nor `-22`.
fn wild_piece(p: &[Elem], text: &str, lang: Language) -> bool {
    let chars = chars_of(text, lang);
    let classes: Vec<Class> = chars.iter().map(|&c| class_of(c)).collect();
    let mut edge = vec![true; chars.len() + 1];
    for r in word_ranges(&classes, lang) {
        edge[r.start + 1..r.end].fill(false);
    }
    let joined = match p {
        [Elem::Star, Elem::Ch('-'), Elem::Star, ..] => true,
        [Elem::Star, Elem::Ch('-'), Elem::Ch(c), ..] => c.is_numeric(),
        _ => false,
    };
    // (The `*` before that hyphen holds from the start of its word.)
    let (from, start): (_, &dyn Fn(usize) -> bool) = if joined {
        (1, &|s| chars[s] == '-' && !edge[s] && !edge[s + 1])
    } else {
        (0, &|s| edge[s])
    };
    // The places (element, character) already seen to lead nowhere.
    let mut seen = HashSet::new();
    (0..chars.len()).any(|s| {
        start(s) && {
            let space = classes[s..].iter().position(|c| *c == Class::Space);
            let end = space.map_or(chars.len(), |n| s + n);
            wild_from(p, from, &chars[..end], s, &edge, lang, &mut seen)
        }
    })
}

/// `p` matches all of `text`, spaces too: `==06-*` finds the fields that
/// start with `06-` (seen in FileMaker 26).
fn wild_field(p: &[Elem], text: &str, lang: Language) -> bool {
    let chars = chars_of(text, lang);
    let mut edge = vec![false; chars.len()];
    edge.push(true);
    wild_from(p, 0, &chars, 0, &edge, lang, &mut HashSet::new())
}

/// Whether the `@` at `i` comes, alone or after others, after a digit and a
/// hyphen: it is then no punctuation. `06-@` finds `06-a`, `06-@@` `06-01`,
/// neither `06--1` (seen in FileMaker 26).
fn after_digit_hyphen(p: &[Elem], i: usize) -> bool {
    let ones = p[..i].iter().rev().take_while(|e| **e == Elem::One);
    let before = &p[..i - ones.count()];
    matches!(before, [.., Elem::Ch(d), Elem::Ch('-')] if d.is_numeric())
}

/// `p` from element `i` on matches `w` from `at` up to an `edge`.
fn wild_from(
    p: &[Elem],
    i: usize,
    w: &[char],
    at: usize,
    edge: &[bool],
    lang: Language,
    seen: &mut HashSet<(usize, usize)>,
) -> bool {
    let Some(e) = p.get(i) else {
        return edge[at];
    };
    if !seen.insert((i, at)) {
        return false;
    }
    if *e == Elem::Star {
        // Where an earlier start of this star went on, so did all that follow.
        return (at..=w.len())
            .take_while(|&j| !seen.contains(&(i + 1, j)))
            .collect::<Vec<_>>()
            .into_iter()
            .any(|j| wild_from(p, i + 1, w, j, edge, lang, seen));
    }
    let mut next = |i, at| wild_from(p, i, w, at, edge, lang, seen);
    match e {
        Elem::Star => false,
        Elem::One => {
            let punct = |c: &char| matches!(class_of(*c), Class::Punct(_));
            w.get(at)
                .is_some_and(|c| !(punct(c) && after_digit_hyphen(p, i)))
                && next(i + 1, at + 1)
        }
        Elem::Digit => w.get(at).is_some_and(|c| c.is_numeric()) && next(i + 1, at + 1),
        Elem::Ch(_) => {
            let run = &p[i..];
            let n = run.iter().take_while(|e| matches!(e, Elem::Ch(_))).count();
            let k = key(lang, &literal(&run[..n]).unwrap_or_default());
            // Texts of one key differ in length by their ligatures only.
            (at + n.div_ceil(3)..=w.len().min(at + 3 * n))
                .any(|j| key(lang, &w[at..j].iter().collect::<String>()) == k && next(i + n, j))
        }
    }
}

/// Splits criterion elements into words with the field's rule.
fn elem_phrase(run: &[Elem], lang: Language) -> Phrase {
    let classes: Vec<Class> = run.iter().map(elem_class).collect();
    let ranges = word_ranges(&classes, lang);
    let text = |r| literal(&run[r]).unwrap_or_default();
    Phrase {
        gaps: gaps(&ranges, run.len(), text, lang),
        wild: literal(run).is_none().then(|| run.to_vec()),
        words: ranges.into_iter().map(|r| run[r].to_vec()).collect(),
    }
}

/// Whether `=` finds the value `raw`, and `*` and `?` don't: a text of line
/// breaks only, any other value without a character to see.
fn blank(ty: FieldType, raw: &str) -> bool {
    match ty {
        FieldType::Text => raw.chars().all(fmcollate::is_separator),
        _ => raw.trim().is_empty(),
    }
}

/// Whether `?` begins a part of a criterion that is more than `?`, outside
/// quotes: FileMaker refuses `mouse ?` and `?mouse`, but not `mouse?`.
fn stray_question(r: &str) -> bool {
    let (mut quoted, mut last) = (false, ' ');
    let mut it = r.chars();
    while let Some(c) = it.next() {
        match c {
            '\\' => _ = it.next(),
            '"' => quoted = !quoted,
            '?' if !quoted && last.is_whitespace() => return r != "?",
            _ => {}
        }
        last = c;
    }
    false
}

fn parse_text(r: &str, mode: Mode, lang: Language) -> TextCrit {
    let chars: Vec<char> = r.chars().collect();
    // An unbalanced quote is dropped (`a"b` = `ab`, FND-01 §2.2 🔸).
    let mut quotes = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        match chars[i] {
            '\\' => i += 1,
            '"' => quotes.push(i),
            _ => {}
        }
        i += 1;
    }
    let drop = (quotes.len() % 2 == 1)
        .then(|| quotes.last().copied())
        .flatten();
    let mut terms = Vec::new();
    let mut run: Vec<Elem> = Vec::new();
    let mut phrase: Option<(bool, Vec<Elem>)> = None;
    let flush = |run: &mut Vec<Elem>, terms: &mut Vec<Term>| {
        let space = |e: &Elem| elem_class(e) == Class::Space;
        for piece in run.split(space).filter(|p| !p.is_empty()) {
            let mut p = elem_phrase(piece, lang);
            // (`日*の` can cover several words of the field.)
            let mut scripts = piece.iter().filter_map(|e| match elem_class(e) {
                Class::Word(c) => Some(words::script(c)),
                _ => None,
            });
            let one = scripts
                .next()
                .is_none_or(|a| scripts.all(|b| a == b) || !lang.weighted());
            terms.push(match p.words.len() {
                1 if one && p.gaps.iter().all(Vec::is_empty) => Term::Word(p.words.remove(0)),
                _ => Term::Phrase(p, false),
            });
        }
        run.clear();
    };
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        i += 1;
        if Some(i - 1) == drop {
            continue;
        }
        let e = if c == '\\' {
            let Some(&n) = chars.get(i) else { break };
            i += 1;
            Elem::Ch(n)
        } else if c == '"' {
            match phrase.take() {
                Some((any, buf)) => {
                    let p = elem_phrase(&buf, lang);
                    // Signs alone too: `"@"` finds the mail addresses, and
                    // `"?"*` no more than `"?"`.
                    if p.words.is_empty() && p.gaps.concat().is_empty() {
                        continue;
                    }
                    let end = |i: usize| chars.get(i).is_none_or(|c| c.is_whitespace());
                    if p.words.is_empty() && chars.get(i) == Some(&'*') && end(i + 1) {
                        i += 1;
                    }
                    terms.push(Term::Phrase(p, any));
                }
                None => {
                    let any = run.last() == Some(&Elem::Star);
                    if any {
                        run.pop();
                    }
                    flush(&mut run, &mut terms);
                    phrase = Some((any, Vec::new()));
                }
            }
            continue;
        } else if let Some((_, buf)) = &mut phrase {
            // Inside quotes, operators are literal.
            buf.push(Elem::Ch(c));
            continue;
        } else {
            match c {
                // Relaxed search: an operator, not text.
                '~' => continue,
                '*' => Elem::Star,
                '@' => Elem::One,
                '#' => Elem::Digit,
                c => Elem::Ch(c),
            }
        };
        match &mut phrase {
            Some((_, buf)) => buf.push(e),
            None => run.push(e),
        }
    }
    flush(&mut run, &mut terms);
    let unquoted = r
        .strip_prefix('"')
        .and_then(|r| r.strip_suffix('"'))
        .unwrap_or(r);
    let whole = (mode == Mode::Field).then(|| elems(unquoted));
    let literal = whole.as_deref().and_then(literal);
    let pattern = whole.filter(|_| literal.is_none());
    TextCrit {
        mode,
        terms,
        literal,
        pattern,
    }
}

fn text_match(tc: &TextCrit, raw: &str, lang: Language) -> bool {
    let (words, gaps) = field_parts(raw, lang);
    let words = &words[..];
    if tc.mode == Mode::Field {
        // `==jean` finds `jean`, not `Jean Dupont` (V01): the value key.
        if let Some(lit) = tc.literal.as_deref() {
            return key(lang, raw) == key(lang, lit);
        }
        // `*` and `@` stand for signs too: `==ann@site.com` finds that address
        // (seen in FileMaker 26).
        return (tc.pattern.as_deref()).is_some_and(|p| wild_field(p, raw, lang));
    }
    let whole_last = tc.mode == Mode::Word;
    tc.terms.iter().all(|t| match t {
        Term::Word(p) => words.iter().any(|w| word_match(p, w, lang, whole_last)),
        // Punctuation only (`%`): in a gap, not inside a word.
        Term::Phrase(p, _) if p.words.is_empty() => {
            let k = &p.gaps[0];
            !k.is_empty() && gaps.iter().any(|g| g.windows(k.len()).any(|w| w == k))
        }
        // With a wildcard, the last word is whole too (`*a-b`: not `a-bc`).
        // Its punctuation is looked for first: most often it is not there.
        Term::Phrase(
            Phrase {
                gaps: gs,
                wild: Some(p),
                ..
            },
            _,
        ) => {
            let texts = || gaps.iter().chain(words.iter().map(|w| &w.key));
            let there =
                |k: &Vec<u8>| k.is_empty() || texts().any(|t| t.windows(k.len()).any(|w| w == k));
            gs.iter().all(there) && wild_piece(p, raw, lang)
        }
        Term::Phrase(
            Phrase {
                words: ws,
                gaps: gs,
                ..
            },
            any,
        ) => {
            let n = ws.len();
            (0..(words.len() + 1).saturating_sub(n)).any(|i| {
                gaps[i].ends_with(&gs[0])
                    && gaps[i + n].starts_with(&gs[n])
                    && gaps[i + 1..i + n] == gs[1..n]
                    && ws.iter().enumerate().all(|(j, p)| {
                        let w = &words[i + j];
                        let last = j + 1 == n;
                        if *any && j == 0 {
                            // `*"pont"` ends at a word end: `Dupont`, not
                            // `Dupontel` (T49).
                            w.key.ends_with(&key(lang, &literal(p).unwrap_or_default()))
                        } else {
                            let whole = *any || !last || whole_last || !gs[n].is_empty();
                            word_match(p, w, lang, whole)
                        }
                    })
            })
        }
    })
}

// ---------------------------------------------------------------- values

const DAY: i128 = cal::DAY_MICROS;
const SEC: i128 = 1_000_000;

/// A timestamp criterion: its first and last day, and the period of its
/// time of day when it has one.
type TsParts = ((i64, i64), Option<(i128, i128)>);

/// The first microsecond of a day serial.
fn day_start(day: i64) -> i128 {
    i128::from(day - 1) * DAY
}

struct Env {
    ctx: Ctx<&'static LocaleElements>,
    num: cal02::Locale,
    today: i64,
}

impl Env {
    fn new<T: Table + ?Sized>(table: &T, today: i64) -> Env {
        let locale = table.locale();
        Env {
            ctx: Ctx {
                locale,
                current_year: i32::try_from(cal::ymd(today).0).unwrap_or(2000),
            },
            num: cal02::Locale {
                decimal: locale.decimal_sep,
                month_first: locale.date_order == DateOrder::Mdy,
            },
            today,
        }
    }

    fn e(&self) -> &'static LocaleElements {
        self.ctx.locale
    }

    /// A stored text as a value of the field type; `None` when invalid.
    fn scalar(&self, ty: FieldType, raw: &str) -> Option<Scalar> {
        match ty {
            FieldType::Text => None,
            FieldType::Number => cal02::text_to_number(raw, &self.num)
                .ok()
                .flatten()
                .map(Scalar::Num),
            FieldType::Date => dt::parse_date(raw, &self.ctx).map(|(s, _)| Scalar::Int(s.into())),
            FieldType::Time => self.time(raw).map(Scalar::Int),
            FieldType::Timestamp => dt::parse_timestamp(raw, &self.ctx).map(Scalar::Int),
        }
    }

    /// A time text, also with an `AM`/`PM` marker the locale lacks
    /// (fr-FR: `8:30:00 AM`, H09).
    fn time(&self, s: &str) -> Option<i128> {
        if let Some((us, _)) = dt::parse_time(s, &self.ctx) {
            return Some(us);
        }
        let s = s.trim();
        let n = s.len().checked_sub(2)?;
        let (rest, marker) = (s.get(..n)?, s.get(n..)?.to_ascii_uppercase());
        let pm = match marker.as_str() {
            "AM" => false,
            "PM" => true,
            _ => return None,
        };
        let (us, _) = dt::parse_time(rest, &self.ctx)?;
        let h = us / (3600 * SEC);
        match (h, pm) {
            (13.., _) => None,
            (12, false) => Some(us - 12 * 3600 * SEC),
            (12, true) => Some(us),
            (_, true) => Some(us + 12 * 3600 * SEC),
            _ => Some(us),
        }
    }

    /// The period a time criterion names: the hour (`8`), the minute
    /// (`8:30`) or the second (`8:30:00`).
    fn time_period(&self, s: &str) -> Option<(i128, i128)> {
        // FND-02 §2.4: 60 minutes or seconds are refused (`8:30:60`).
        let over = s.split(self.e().time_sep).skip(1).any(|p| {
            let d: String = p.chars().take_while(char::is_ascii_digit).collect();
            d.parse::<u32>().is_ok_and(|v| v >= 60)
        });
        if over {
            return None;
        }
        let us = self.time(s)?;
        let span = match s.matches(self.e().time_sep).count() {
            0 => 3600 * SEC,
            1 => 60 * SEC,
            _ if s.contains(self.e().decimal_sep) => 1,
            _ => SEC,
        };
        Some((us, us + span - 1))
    }

    /// A date operand of a comparison or a range: `//` is today there too
    /// (FND-01 §2.1), else [`Self::date_period`].
    fn date_operand(&self, s: &str) -> Result<(i64, i64), ()> {
        match s {
            "//" => Ok((self.today, self.today)),
            s => self.date_period(s),
        }
    }

    /// The days a date criterion names: a year (`2020`), a month
    /// (`01/2020`) or a day. `Err` is alert V.
    fn date_period(&self, s: &str) -> Result<(i64, i64), ()> {
        // FND-02 §2.3: a time after the date is refused (G42).
        if s.contains(char::is_whitespace) {
            return Err(());
        }
        let year = |y: &str| -> Result<i64, ()> {
            let ok = (3..=4).contains(&y.len()) && y.bytes().all(|b| b.is_ascii_digit());
            let y: i64 = if ok { y.parse().map_err(|_| ())? } else { -1 };
            if (1..=4000).contains(&y) {
                Ok(y)
            } else {
                Err(())
            }
        };
        if s.bytes().all(|b| b.is_ascii_digit()) {
            let y = year(s)?;
            return Ok((cal::serial(y, 1, 1), cal::serial(y, 12, 31)));
        }
        let sep = s.chars().find(|c| !c.is_ascii_digit());
        let parts: Vec<&str> = sep.map(|c| s.split(c).collect()).unwrap_or_default();
        // v1.2: two parts are a month and a year when the year has four
        // digits, else a day and a month of the current year; v1.3: so
        // `05/26` is month 26, alert V.
        if let [a, b] = parts[..] {
            let (m, y) = match self.e().date_order {
                DateOrder::Ymd => (b, a),
                _ => (a, b),
            };
            if let (4, Ok(y)) = (y.len(), year(y)) {
                let m: i64 = m.parse().map_err(|_| ())?;
                if !(1..=12).contains(&m) {
                    return Err(());
                }
                return Ok((
                    cal::serial(y, m, 1),
                    cal::serial(y, m, cal::days_in_month(y, m)),
                ));
            }
        }
        // A day; two-digit and missing years follow CAL-15.
        dt::parse_date(s, &self.ctx).map(|(d, _)| (d, d)).ok_or(())
    }

    fn date_like(&self, s: &str) -> bool {
        let e = self.e();
        let mut outside = outside_braces();
        s.chars()
            .filter(|&c| outside(c))
            .any(|c| c == e.date_sep || matches!(c, '/' | '.' | '-') && c != e.time_sep)
    }

    /// A timestamp criterion: a date period, or a date and a time. A time
    /// alone is `Ok(None)` (finds nothing, S06).
    fn timestamp_period(&self, s: &str) -> Result<Option<(i128, i128)>, ()> {
        Ok(match self.timestamp_parts(s)? {
            None => None,
            Some(((lo, hi), None)) => Some((day_start(lo), day_start(hi) + DAY - 1)),
            Some(((lo, hi), Some((t0, t1)))) if lo == hi => {
                Some((day_start(lo) + t0, day_start(lo) + t1))
            }
            // ponytail: days with a time (`2020 08:30`) are a plain
            // criterion only (G63, see `compile`); in a range or a
            // comparison they are refused (🔸).
            Some(_) => return Err(()),
        })
    }

    /// A timestamp criterion's days and, when given, the period of its
    /// time of day. A time alone is `Ok(None)` (finds nothing, S06); a
    /// time of 24 h or more is refused (FND-02 G66).
    fn timestamp_parts(&self, s: &str) -> Result<Option<TsParts>, ()> {
        let (d, rest) = match s.split_once(char::is_whitespace) {
            Some((d, r)) => (d, r.trim()),
            None => (s, ""),
        };
        let all_digits = d.bytes().all(|b| b.is_ascii_digit());
        // A year, also with a time (`2020 08:30`, G63).
        let year = all_digits && (rest.is_empty() || d.len() == 4);
        if !self.date_like(d) && !year {
            return Ok(None);
        }
        let days = self.date_operand(d)?;
        if rest.is_empty() {
            return Ok(Some((days, None)));
        }
        let (t0, t1) = self.time_period(rest).ok_or(())?;
        if t0 >= DAY {
            return Err(());
        }
        Ok(Some((days, Some((t0, t1)))))
    }

    /// The period an operand names, `Ok(None)` when it names none.
    fn period(
        &self,
        ty: FieldType,
        lang: Language,
        s: &str,
        field: &str,
    ) -> Result<Option<(Scalar, Scalar)>, FindError> {
        let invalid = |_| FindError::InvalidDate {
            field: field.to_string(),
        };
        let int = |(a, b): (i128, i128)| (Scalar::Int(a), Scalar::Int(b));
        Ok(match ty {
            FieldType::Text => Some((Scalar::Key(key(lang, s)), Scalar::Key(key(lang, s)))),
            FieldType::Number => match cal02::text_to_number(s, &self.num) {
                Ok(Some(n)) => Some((Scalar::Num(n.clone()), Scalar::Num(n))),
                _ => None,
            },
            FieldType::Date => {
                let (a, b) = self.date_operand(s).map_err(invalid)?;
                Some(int((a.into(), b.into())))
            }
            FieldType::Time => Some(int(self.time_period(s).ok_or_else(|| {
                FindError::InvalidTime {
                    field: field.to_string(),
                }
            })?)),
            FieldType::Timestamp => self.timestamp_period(s).map_err(invalid)?.map(int),
        })
    }

    /// Whether record `id` of `table` meets a criterion: with one of the
    /// field's repetitions (REC-04 §2.5: the index holds a value written in
    /// any of them), and for `=` with every repetition empty (🔸).
    fn meets<T: Table + ?Sized>(
        &self,
        table: &T,
        (field, ty, lang, c): &Compiled,
        id: RecordId,
    ) -> bool {
        let mut reps = 1..=table.repetitions(field);
        let hit = |r: usize| self.matches(c, *ty, *lang, id, &table.repetition(id, field, r));
        match c {
            Crit::Blank | Crit::Empty => reps.all(hit),
            _ => reps.any(hit),
        }
    }

    fn compile<T: Table + ?Sized>(
        &self,
        table: &T,
        field: &str,
        ty: FieldType,
        lang: Language,
        s: &str,
    ) -> Result<Crit, FindError> {
        let s = s.trim();
        let (mode, r) = if let Some(r) = s.strip_prefix("==") {
            (Mode::Field, r.trim())
        } else if let Some(r) = s.strip_prefix('=') {
            (Mode::Word, r.trim())
        } else {
            (Mode::Prefix, s)
        };
        let wrap = |c: Cond| {
            if ty == FieldType::Text {
                Crit::AnyWord(c)
            } else {
                Crit::Cond(c)
            }
        };
        let text = |r: &str| {
            let tc = parse_text(r, mode, lang);
            // (`=="..."` has no word, but a text to compare.)
            let whole = |t: &String| !key(lang, t).is_empty();
            if tc.terms.is_empty() && !tc.literal.as_ref().is_some_and(whole) {
                Crit::Nothing
            } else {
                Crit::Text(tc)
            }
        };
        // (What they do in dates and times, and after `==`, is not known.)
        let asked = matches!(ty, FieldType::Text | FieldType::Number) && mode != Mode::Field;
        if asked && stray_question(r) {
            return Err(FindError::EmptyRequest);
        }
        match r {
            "" if mode == Mode::Field => return Ok(Crit::Empty),
            "" => return Ok(Crit::Blank),
            // FND-D1 R2: after `==` everything is one text.
            _ if ty == FieldType::Text && mode == Mode::Field && r != "*" => return Ok(text(r)),
            "!" => return Ok(Crit::Ids(self.duplicates(table, field, ty, lang))),
            "*" => return Ok(Crit::NonEmpty),
            "?" if ty == FieldType::Text => return Ok(Crit::Nothing),
            "?" => return Ok(Crit::Invalid),
            "//" => {
                let d = i128::from(self.today);
                return Ok(match ty {
                    FieldType::Date => {
                        Crit::Cond(Cond::In(Some(Scalar::Int(d)), Some(Scalar::Int(d))))
                    }
                    FieldType::Timestamp => Crit::Cond(Cond::In(
                        Some(Scalar::Int((d - 1) * DAY)),
                        Some(Scalar::Int(d * DAY - 1)),
                    )),
                    _ => Crit::Nothing,
                });
            }
            _ => {}
        }
        // Signs in quotes are a whole line of the stored text too (`"-"`).
        if ty == FieldType::Number
            && let Some(q) = r.strip_prefix('"').and_then(|r| r.strip_suffix('"'))
            && !q.contains('"')
            && field_words(q, lang).is_empty()
        {
            return Ok(Crit::Line(key(lang, q)));
        }
        if let Some((op, operand)) = split_op(r) {
            // FND-D1 R9: refused, else `>` finds every record with a word.
            if operand.is_empty() {
                return Err(FindError::NonConforming {
                    field: field.to_string(),
                });
            }
            let Some((lo, hi)) = self.period(ty, lang, operand, field)? else {
                return Ok(Crit::Nothing);
            };
            return Ok(wrap(match op {
                Op::Lt => Cond::Lt(lo),
                Op::Le => Cond::In(None, Some(hi)),
                Op::Gt => Cond::Gt(hi),
                Op::Ge => Cond::In(Some(lo), None),
            }));
        }
        // `{1...5}/*/2020`: the range is in a part of the date.
        let braces = r.contains('{')
            && matches!(ty, FieldType::Date | FieldType::Time | FieldType::Timestamp);
        if !braces && let Some((a, b)) = split_range(r, ty == FieldType::Text) {
            let side = |x: &str| -> Result<Option<Option<(Scalar, Scalar)>>, FindError> {
                if x.is_empty() {
                    Ok(None)
                } else {
                    self.period(ty, lang, x, field).map(Some)
                }
            };
            let (a, b) = (side(a)?, side(b)?);
            if matches!(a, Some(None)) || matches!(b, Some(None)) {
                return Ok(Crit::Nothing);
            }
            return Ok(wrap(Cond::In(
                a.flatten().map(|p| p.0),
                b.flatten().map(|p| p.1),
            )));
        }
        if ty == FieldType::Text {
            return Ok(text(r));
        }
        let pattern = elems(r);
        let wildcard = braces || pattern.iter().any(|e| !matches!(e, Elem::Ch(_)));
        let refused = |()| FindError::NonConforming {
            field: field.to_string(),
        };
        // A number alone, `3`, is a month of the current year.
        let month = ends(r).is_some_and(|e| within(e, 1, 12).is_ok());
        if ty == FieldType::Date && (wildcard || month) {
            return self.date_parts(r).map_err(refused);
        }
        if wildcard
            && ty == FieldType::Time
            && let Some(c) = self.time_parts(r).map_err(refused)?
        {
            return Ok(c);
        }
        if wildcard && ty == FieldType::Timestamp {
            // `*/01/2020`, `15/01/2020 *`, `*/*/2020 {8...10}:*`: the date's
            // parts, then the time's.
            let (d, t) = r.split_once(char::is_whitespace).unwrap_or((r, "*"));
            let t = t.trim();
            let any_time = matches!(t, "" | "*");
            if self.date_like(d) || ends(d).is_some_and(|e| !any_time || is_year(e)) {
                let date = || self.date_parts(d).map_err(refused);
                if any_time {
                    return date();
                }
                if let Some(t) = self.time_parts(t).map_err(refused)? {
                    return Ok(Crit::All(vec![date()?, t]));
                }
            }
            // A time alone finds nothing.
            if braces {
                return Ok(Crit::Nothing);
            }
        }
        if wildcard {
            return Ok(Crit::Pattern(pattern));
        }
        if ty == FieldType::Number {
            // Each word is a criterion (`1 2` finds nothing); a word with
            // no digit matches the stored text (`abc`), signs alone a whole
            // line of it (`-`: not `-5`).
            let parts = r
                .split_whitespace()
                .map(|p| match cal02::text_to_number(p, &self.num) {
                    Ok(Some(n)) => {
                        Crit::Cond(Cond::In(Some(Scalar::Num(n.clone())), Some(Scalar::Num(n))))
                    }
                    Ok(None) if field_words(p, lang).is_empty() => {
                        Crit::Line(key(lang, &literal(&elems(p)).unwrap_or_default()))
                    }
                    Ok(None) => text(p),
                    Err(_) => Crit::Nothing,
                });
            return Ok(Crit::All(parts.collect()));
        }
        if ty == FieldType::Date
            && let Some(day) = self.weekday(r)
        {
            return Ok(Crit::Weekday(day));
        }
        if ty == FieldType::Timestamp
            && let Ok(Some(((lo, hi), Some((t0, t1))))) = self.timestamp_parts(r)
            && lo != hi
        {
            // Days and a time of day (`2020 08:30`, G63).
            return Ok(Crit::All(vec![
                Crit::Cond(Cond::In(
                    Some(Scalar::Int(day_start(lo))),
                    Some(Scalar::Int(day_start(hi) + DAY - 1)),
                )),
                Crit::TimeOfDay(Cond::In(Some(Scalar::Int(t0)), Some(Scalar::Int(t1)))),
            ]));
        }
        Ok(match self.period(ty, lang, r, field)? {
            Some((lo, hi)) => Crit::Cond(Cond::In(Some(lo), Some(hi))),
            None => Crit::Nothing,
        })
    }

    /// A day name (FND-02 §2.3): the locale's or the application's, French
    /// or English, in any case; an English one also in three letters (§2.6).
    /// 1 = Sunday.
    // ponytail: FileMaker refuses a French one in a step's stored request
    // (D41) and takes it typed (D43); here both are taken.
    fn weekday(&self, s: &str) -> Option<i64> {
        let s = s.to_lowercase();
        let i = self
            .e()
            .day_names
            .iter()
            .map(String::as_str)
            .chain(cal15::DAYS_FR)
            .chain(cal15::DAYS_EN)
            .chain(cal15::DAYS_EN.map(|n| &n[..3]))
            .position(|n| n.to_lowercase() == s)?;
        Some(i as i64 % 7 + 1)
    }

    /// A time criterion with wildcards whose parts are each `*` or a
    /// number (`8:*`, `*:30:*`); `None` otherwise (a text pattern).
    fn time_parts(&self, s: &str) -> Result<Option<Crit>, ()> {
        let mut outside = outside_braces();
        let mut parts = [ANY; 3];
        for (i, p) in s
            .split(|c| outside(c) && c == self.e().time_sep)
            .enumerate()
        {
            let (Some(slot), Some(p)) = (parts.get_mut(i), ends(p)) else {
                return if s.contains('{') { Err(()) } else { Ok(None) };
            };
            *slot = if i == 0 { span(p) } else { within(p, 0, 59)? };
        }
        Ok(Some(Crit::TimeParts(parts)))
    }

    /// A date criterion with wildcards or ranges: each part is `*`, a number
    /// or `{1...5}` (`*/1/2020` = `*/01/2020`, `*/5/*`, `*/*/{2019...2021}`).
    /// A part that mixes them is alert N, and so is a day or a month that
    /// can't be. Two parts are month and year when the last has four digits,
    /// else day and month of the current year (`05/*`, `*/05`, v1.2 §2.4).
    /// One is a year with four digits, else a month of the current year.
    /// 🔸 Two parts where dates start with the year: not observed.
    fn date_parts(&self, s: &str) -> Result<Crit, ()> {
        let mut outside = outside_braces();
        let sep = s
            .chars()
            .find(|&c| outside(c) && !c.is_ascii_digit() && !matches!(c, '*' | '@' | '#' | '}'));
        let mut outside = outside_braces();
        let parts = s
            .split(|c| outside(c) && Some(c) == sep)
            .map(|p| ends(p).ok_or(()))
            .collect::<Result<Vec<_>, _>>()?;
        // A year of two digits follows CAL-15.
        let year = |e: Ends| {
            let lo = self.ctx.current_year as i64 - 69;
            span(e.map(|n| match n {
                Some((1 | 2, y)) => Some((4, lo + (y - lo).rem_euclid(100))),
                n => n,
            }))
        };
        let current = i64::from(self.ctx.current_year);
        let current = (current, current);
        let day = |e| within(e, 1, 31);
        let month = |e| within(e, 1, 12);
        let day_month = |a, b| match self.e().date_order {
            DateOrder::Mdy => Ok::<_, ()>([day(b)?, month(a)?]),
            _ => Ok([day(a)?, month(b)?]),
        };
        let [d, m, y] = match (self.e().date_order, &parts[..]) {
            (_, &[a]) if is_year(a) => [ANY, ANY, year(a)],
            (_, &[a]) => [ANY, month(a)?, current],
            (DateOrder::Ymd, &[a, b]) if is_year(a) => [ANY, month(b)?, year(a)],
            (DateOrder::Ymd, &[a, b]) => [day(b)?, month(a)?, current],
            (_, &[a, b]) if is_year(b) => [ANY, month(a)?, year(b)],
            (_, &[a, b]) => {
                let [d, m] = day_month(a, b)?;
                [d, m, current]
            }
            (DateOrder::Ymd, &[a, b, c]) => [day(c)?, month(b)?, year(a)],
            (_, &[a, b, c]) => {
                let [d, m] = day_month(a, b)?;
                [d, m, year(c)]
            }
            _ => return Err(()),
        };
        Ok(Crit::DateParts([d, m, y]))
    }

    /// `!`: the records whose value occurs more than once, by key (text)
    /// or by value.
    fn duplicates<T: Table + ?Sized>(
        &self,
        table: &T,
        field: &str,
        ty: FieldType,
        lang: Language,
    ) -> HashSet<RecordId> {
        let mut vals: Vec<(Scalar, RecordId)> = table
            .records()
            .into_iter()
            .filter_map(|id| {
                let raw = table.value(id, field);
                let v = match ty {
                    _ if raw.is_empty() => None,
                    FieldType::Text => Some(Scalar::Key(key(lang, &raw))),
                    _ => self.scalar(ty, &raw),
                };
                v.map(|v| (v, id))
            })
            .collect();
        vals.sort_by(|a, b| a.0.cmp(&b.0));
        vals.chunk_by(|a, b| a.0.cmp(&b.0).is_eq())
            .filter(|g| g.len() > 1)
            .flatten()
            .map(|(_, id)| *id)
            .collect()
    }

    fn matches(&self, c: &Crit, ty: FieldType, lang: Language, id: RecordId, raw: &str) -> bool {
        match c {
            Crit::Nothing => false,
            Crit::Blank => blank(ty, raw),
            Crit::Empty => raw.is_empty(),
            Crit::NonEmpty => !blank(ty, raw),
            Crit::Invalid => !blank(ty, raw) && self.scalar(ty, raw).is_none(),
            Crit::Ids(ids) => ids.contains(&id),
            Crit::Text(tc) => text_match(tc, raw, lang),
            Crit::Line(k) => {
                let mut lines = raw.split(fmcollate::is_separator);
                !k.is_empty() && lines.any(|l| key(lang, l) == *k)
            }
            Crit::DateParts(parts) => dt::parse_date(raw, &self.ctx).is_some_and(|(d, _)| {
                let (y, m, day) = cal::ymd(d);
                parts
                    .iter()
                    .zip([day, m, y])
                    .all(|(p, v)| (p.0..=p.1).contains(&v))
            }),
            Crit::TimeParts(parts) => {
                let us = match ty {
                    FieldType::Timestamp => {
                        dt::parse_timestamp(raw, &self.ctx).map(|us| us.rem_euclid(DAY))
                    }
                    _ => self.time(raw),
                };
                us.is_some_and(|us| {
                    let s = i64::try_from(us.div_euclid(SEC)).unwrap_or(i64::MAX);
                    parts
                        .iter()
                        .zip([s / 3600, s / 60 % 60, s % 60])
                        .all(|(p, v)| (p.0..=p.1).contains(&v))
                })
            }
            Crit::Weekday(day) => {
                dt::parse_date(raw, &self.ctx).is_some_and(|(d, _)| cal::day_of_week(d) == *day)
            }
            Crit::TimeOfDay(cond) => dt::parse_timestamp(raw, &self.ctx)
                .is_some_and(|us| cond.holds(&Scalar::Int(us.rem_euclid(DAY)))),
            Crit::AnyWord(cond) => field_words(raw, lang)
                .into_iter()
                .any(|w| cond.holds(&Scalar::Key(w.key))),
            Crit::Cond(cond) => self.scalar(ty, raw).is_some_and(|v| cond.holds(&v)),
            Crit::Pattern(p) => !raw.is_empty() && wild(p, &chars_of(raw, lang), lang),
            Crit::All(cs) => cs.iter().all(|c| self.matches(c, ty, lang, id, raw)),
        }
    }
}
