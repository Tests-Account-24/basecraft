//! FND-04: sorting records.
//!
//! - [`sort`]: a stable sort of a found set **taken in creation order**
//!   (§2.3) by a list of [`SortKey`]s, with value lists (§2.4), related
//!   fields through a [`SortContext`] (§2.5), the sort language (§2.6) and
//!   summary regroups (§2.7).
//! - [`FoundSet`]: the window's found set and `Get ( SortState )`, kept
//!   through edits, new records and finds (§2.8); FND-05 omit, omit
//!   multiple, show omitted only and show all.
//! - [`stored`]: the stored sort entry (§2.9).
//!
//! A repeating field sorts by repetition 1, which is what
//! [`Table::value`] gives.

use std::cmp::Ordering;
use std::fmt;

use cal02::Number;

use super::{Env, FieldType, Language, RecordId, Scalar, Table, words};

pub mod stored;

/// The direction of a key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Order {
    Ascending,
    Descending,
    /// « Tri selon liste de valeurs »: the list's items, in order. An item
    /// `-` is a separator, where the empty values go (🔸 §2.4).
    ValueList(Vec<String>),
    /// A value-list key stored with the direction `01` (§2.9.1): the exact
    /// reverse of [`Order::ValueList`].
    ReversedValueList(Vec<String>),
}

/// One line of *Ordre de tri*.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SortKey {
    /// A field of the table, or `occurrence::field` for a related field.
    pub field: String,
    pub order: Order,
    /// « Ignorer la langue de la rubrique »: this language instead of the
    /// field's index language. Text keys only; ignored otherwise.
    pub language: Option<Language>,
    /// « Retrier selon rubrique de type Statistique »: the summary field.
    pub regroup: Option<String>,
}

impl SortKey {
    pub fn new(field: &str, order: Order) -> Self {
        SortKey {
            field: field.to_string(),
            order,
            language: None,
            regroup: None,
        }
    }
}

/// The *Tri* dialog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SortSpec {
    pub keys: Vec<SortKey>,
    /// « Par ordre croissant, trier les enregistrements vierges en
    /// dernier » (off by default).
    pub blanks_last: bool,
    /// « Conserver l'ordre de tri » (on by default).
    pub keep_sorted: bool,
}

impl SortSpec {
    pub fn new(keys: Vec<SortKey>) -> Self {
        SortSpec {
            keys,
            blanks_last: false,
            keep_sorted: true,
        }
    }
}

/// What a sort needs beyond the table: related fields and summaries.
pub trait SortContext {
    /// The type and index language of `occurrence::field`.
    fn related_field(&self, _occurrence: &str, _field: &str) -> Option<(FieldType, Language)> {
        None
    }
    /// `occurrence::field` for `record`: the field of the **first related
    /// record**, in the relationship's order (SCH-04 §2.4). `None` without
    /// related records, which sorts after every value (§2.10).
    fn related_value(&self, _record: RecordId, _occurrence: &str, _field: &str) -> Option<String> {
        None
    }
    /// The summary field `field` over `records`; `None` is empty.
    fn summary(&self, _field: &str, _records: &[RecordId]) -> Option<Number> {
        None
    }
}

/// No related fields, no summaries.
impl SortContext for () {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SortError {
    /// No such field (or related field).
    UnknownField(String),
}

impl fmt::Display for SortError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SortError::UnknownField(n) => write!(f, "no field {n}"),
        }
    }
}

impl std::error::Error for SortError {}

/// A value as a key sees it.
#[derive(Debug, Clone)]
enum Val {
    Empty,
    /// The value, and the accent tie-break of text.
    Value(Scalar, Vec<u8>),
    /// Not a value of the field type (`abc` in a number field): after
    /// every value, all alike.
    Invalid,
    /// No related record: after everything else (§2.10, S100, S101).
    Missing,
}

impl Val {
    /// Empty first, values, then invalid values, then missing records.
    fn cmp(&self, o: &Val) -> Ordering {
        match (self, o) {
            (Val::Missing, Val::Missing) => Ordering::Equal,
            (Val::Missing, _) => Ordering::Greater,
            (_, Val::Missing) => Ordering::Less,
            (Val::Empty, Val::Empty) => Ordering::Equal,
            (Val::Empty, _) => Ordering::Less,
            (_, Val::Empty) => Ordering::Greater,
            (Val::Value(a, x), Val::Value(b, y)) => a.cmp(b).then_with(|| x.cmp(y)),
            (Val::Value(..), Val::Invalid) => Ordering::Less,
            (Val::Invalid, Val::Value(..)) => Ordering::Greater,
            (Val::Invalid, Val::Invalid) => Ordering::Equal,
        }
    }

    /// A value-list match: the same value, accents ignored (§2.4: Français
    /// `Marie` matches `marié`).
    fn matches(&self, o: &Val) -> bool {
        match (self, o) {
            (Val::Empty, Val::Empty) => true,
            (Val::Value(a, _), Val::Value(b, _)) => a.cmp(b).is_eq(),
            (Val::Invalid, Val::Invalid) => true,
            _ => false,
        }
    }
}

const LINE_BREAKS: [char; 4] = ['\r', '\n', '\u{2028}', '\u{2029}'];

/// What a text sorts by. In the weighted languages it begins with the first
/// word of its first line (§2.2: `@home`, `(home)` and `"home"` sort as
/// `home`), in *Unicode* only spaces are passed over. A first line without
/// any word is empty, whatever follows it.
fn from_first_word(lang: Language, raw: &str) -> &str {
    let line_break = |c| LINE_BREAKS.contains(&c);
    let passed = |c: char| match words::class(c) {
        _ if line_break(c) => false,
        _ if !lang.weighted() => matches!(c, ' ' | '\u{3000}'),
        // Spaces that join words.
        None => !matches!(c, '\u{a0}' | '\u{202f}' | '\u{85}'),
        // Symbols such as `★`, but not the emoji blocks.
        Some(class) => class == words::Class::Emoji && c < '\u{1f000}',
    };
    let s = raw.trim_start_matches(passed);
    if s.starts_with(line_break) { "" } else { s }
}

/// The sort key (REC-03c) and accent tie-break of a text, or of its part from
/// the first word on ([`from_first_word`]). Every character of it counts, in the collation's own order
/// (space < `-` < `@` < `#` < letters). A character the tables do not cover
/// falls back to *Unicode*.
fn text_val(lang: Language, s: &str) -> Val {
    let key = |s: &str| {
        let k = fmcollate::sort_key(lang, s)
            .or_else(|_| fmcollate::sort_key(Language::Unicode, s))
            .ok()
            .flatten()
            .unwrap_or_default();
        k.get(1..).unwrap_or_default().to_vec()
    };
    // A line break sorts before a space (§2.13, S118): the tables give it no
    // weight, and the code units of *Unicode* leave it out.
    let line_break = [0, if lang.weighted() { 0 } else { 13 }];
    let lines: Vec<_> = s.split(LINE_BREAKS).map(key).collect();
    let k = lines.join(&line_break[..]);
    Val::Value(Scalar::Key(k), fmcollate::sort_accents(lang, s))
}

fn value_of(env: &Env, ty: FieldType, lang: Language, raw: &str) -> Val {
    // A value without any word (`?`, `-`) is among the empty ones.
    let s = from_first_word(lang, raw);
    if s.is_empty() {
        return Val::Empty;
    }
    match ty {
        FieldType::Text => text_val(lang, s),
        _ => match env.scalar(ty, raw) {
            Some(v) => Val::Value(v, Vec::new()),
            None => Val::Invalid,
        },
    }
}

/// The entries of a value list a key sorts by (§2.4).
struct Entries(Option<Vec<Val>>);

impl Entries {
    fn new(env: &Env, ty: FieldType, lang: Language, order: &Order) -> Self {
        let (Order::ValueList(items) | Order::ReversedValueList(items)) = order else {
            return Self(None);
        };
        let entry = |i: &String| match i.as_str() {
            "-" => Val::Empty,
            i => Self::value(env, ty, lang, i),
        };
        Self(Some(items.iter().map(entry).collect()))
    }

    /// What is compared with an entry: unlike in the order of the other
    /// records, the signs before a text's first word count.
    fn value(env: &Env, ty: FieldType, lang: Language, raw: &str) -> Val {
        match value_of(env, ty, lang, raw) {
            Val::Value(..) if ty == FieldType::Text => text_val(lang, raw),
            v => v,
        }
    }

    /// The place of the entry `raw` belongs to, the last one when several
    /// are the same value; after all of them without one.
    fn place(&self, env: &Env, ty: FieldType, lang: Language, raw: &str) -> usize {
        let Some(items) = &self.0 else {
            return usize::MAX;
        };
        let v = Self::value(env, ty, lang, raw);
        let at = items.iter().rposition(|i| i.matches(&v));
        at.unwrap_or(usize::MAX)
    }
}

/// What makes a sort group (FND-06 §2.5): two values are in the same group
/// when they are equal in the sort comparison of their field (§2.2). Text
/// in Français and *Par défaut*: case ignored, accents counted, and no
/// expansion (`Straße` ≠ `strasse`: [`fmcollate::sort_key`] expands `ß`
/// and `æ`, but the accent tie-break marks the expanded letter, so the
/// pair still differs). *Unicode*: the same code units. Numbers compare
/// by value (`1,5` = `1,50`). Every empty value is one group, and so are
/// those that belong to one entry of the value list sorted by.
#[derive(Debug, Clone)]
pub struct GroupKey(usize, Val);

impl PartialEq for GroupKey {
    fn eq(&self, o: &Self) -> bool {
        self.0 == o.0 && (self.0 < usize::MAX || self.1.cmp(&o.1).is_eq())
    }
}

impl Eq for GroupKey {}

/// The [`GroupKey`] of `value` in field `field` (its type and index
/// language); `None` when the table has no such field.
pub fn group_key<T: Table + ?Sized>(table: &T, field: &str, value: &str) -> Option<GroupKey> {
    let (ty, lang) = table.field(field)?;
    let v = value_of(&Env::new(table, 0), ty, lang, value);
    Some(GroupKey(usize::MAX, v))
}

/// The [`GroupKey`]s of `records`, sorted by `key`.
pub(crate) fn group_keys<T: Table + ?Sized>(
    table: &T,
    key: &SortKey,
    records: &[RecordId],
) -> Option<Vec<GroupKey>> {
    let (ty, lang) = table.field(&key.field)?;
    let env = Env::new(table, 0);
    let items = Entries::new(&env, ty, lang, &key.order);
    let of = |&r: &RecordId| {
        let raw = table.value(r, &key.field);
        let place = items.place(&env, ty, lang, &raw);
        GroupKey(place, value_of(&env, ty, lang, &raw))
    };
    Some(records.iter().map(of).collect())
}

/// One key, ready: each record's (value-list rank, value).
struct Column {
    vals: Vec<(usize, Val)>,
    descending: bool,
    value_list: bool,
    /// §2.9.1: a value-list order reversed as a whole.
    reversed: bool,
}

impl Column {
    fn cmp(&self, a: usize, b: usize, blanks_last: bool) -> Ordering {
        let o = self.cmp_forward(a, b, blanks_last);
        if self.reversed { o.reverse() } else { o }
    }

    fn cmp_forward(&self, a: usize, b: usize, blanks_last: bool) -> Ordering {
        let ((ra, va), (rb, vb)) = (&self.vals[a], &self.vals[b]);
        let rank = ra.cmp(rb);
        if rank.is_ne() || (self.value_list && *ra < usize::MAX) {
            // Records matching the same item tie (§2.4 step 3).
            return rank;
        }
        let empty_last = blanks_last || self.descending;
        match (va, vb) {
            (Val::Empty, Val::Empty) => Ordering::Equal,
            (Val::Empty, _) if empty_last => Ordering::Greater,
            (_, Val::Empty) if empty_last => Ordering::Less,
            _ if self.descending => va.cmp(vb).reverse(),
            _ => va.cmp(vb),
        }
    }
}

/// Sorts `records` by `spec` (§2.2–§2.7): a stable sort of the records in
/// **creation order** (their order in [`Table::records`]), whatever their
/// current order.
pub fn sort<T: Table + ?Sized>(
    table: &T,
    ctx: &dyn SortContext,
    records: &[RecordId],
    spec: &SortSpec,
) -> Result<Vec<RecordId>, SortError> {
    let wanted: std::collections::HashSet<_> = records.iter().collect();
    let recs: Vec<RecordId> = table
        .records()
        .into_iter()
        .filter(|id| wanted.contains(id))
        .collect();
    // ponytail: no `today`; stored values carry four-digit years.
    let env = Env::new(table, 0);
    let mut cols = Vec::new();
    for k in &spec.keys {
        let related = k.field.split_once("::");
        let (ty, index_lang) = match related {
            Some((o, f)) => ctx.related_field(o, f),
            None => table.field(&k.field),
        }
        .ok_or_else(|| SortError::UnknownField(k.field.clone()))?;
        let lang = match ty {
            FieldType::Text => k.language.unwrap_or(index_lang),
            _ => index_lang,
        };
        let items = Entries::new(&env, ty, lang, &k.order);
        let vals = recs
            .iter()
            .map(|&id| {
                let raw = match related {
                    Some((o, f)) => ctx.related_value(id, o, f),
                    None => Some(table.value(id, &k.field)),
                };
                let Some(raw) = raw else {
                    return (usize::MAX, Val::Missing);
                };
                let rank = items.place(&env, ty, lang, &raw);
                (rank, value_of(&env, ty, lang, &raw))
            })
            .collect();
        cols.push(Column {
            vals,
            descending: k.order == Order::Descending,
            value_list: items.0.is_some(),
            reversed: matches!(k.order, Order::ReversedValueList(_)),
        });
    }
    let blanks = spec.blanks_last;
    let eq = |c: &Column, a: usize, b: usize| c.cmp(a, b, blanks).is_eq();
    let mut order: Vec<usize> = (0..recs.len()).collect();
    order.sort_by(|&a, &b| {
        cols.iter()
            .map(|c| c.cmp(a, b, blanks))
            .find(|o| o.is_ne())
            .unwrap_or(Ordering::Equal)
    });
    // §2.7: level by level, inside the groups of the keys before, the
    // groups of equal key are ordered by their summary (stable).
    for (level, k) in spec.keys.iter().enumerate() {
        let Some(sf) = &k.regroup else { continue };
        let col = &cols[level];
        let mut out = Vec::with_capacity(order.len());
        for block in order.chunk_by(|&a, &b| cols[..level].iter().all(|c| eq(c, a, b))) {
            let mut groups: Vec<(Option<Number>, &[usize])> = block
                .chunk_by(|&a, &b| eq(col, a, b))
                .map(|g| {
                    let ids: Vec<RecordId> = g.iter().map(|&i| recs[i]).collect();
                    (ctx.summary(sf, &ids), g)
                })
                .collect();
            groups.sort_by(|(x, _), (y, _)| {
                let o = match (x, y) {
                    (Some(x), Some(y)) => x.compare(y),
                    (x, y) => x.is_some().cmp(&y.is_some()),
                };
                if col.descending { o.reverse() } else { o }
            });
            out.extend(groups.into_iter().flat_map(|(_, g)| g));
        }
        order = out;
    }
    Ok(order.into_iter().map(|i| recs[i]).collect())
}

/// `Get ( SortState )`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortState {
    Unsorted = 0,
    Sorted = 1,
    PartlySorted = 2,
}

/// *Ignorer enregistrements suivants* refused n (FND-05 §2.2): the
/// dialog stays open with n replaced by `max` (count − position + 1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OmitError {
    OutOfRange { max: usize },
}

impl fmt::Display for OmitError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            OmitError::OutOfRange { max } => write!(f, "at most {max} records"),
        }
    }
}

impl std::error::Error for OmitError {}

/// A window's found set: its order, current record and sort state
/// (FND-04 §2.8, FND-05).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundSet {
    pub records: Vec<RecordId>,
    /// The current record's index in `records`.
    pub current: usize,
    pub state: SortState,
    /// The last sort; the dialog opens with it.
    pub spec: Option<SortSpec>,
}

impl FoundSet {
    /// An unsorted found set, on its first record.
    pub fn new(records: Vec<RecordId>) -> Self {
        FoundSet {
            records,
            current: 0,
            state: SortState::Unsorted,
            spec: None,
        }
    }

    pub fn current_record(&self) -> Option<RecordId> {
        self.records.get(self.current).copied()
    }

    /// `Get ( RecordNumber )`: the current position, 0 when empty.
    pub fn record_number(&self) -> usize {
        if self.records.is_empty() {
            0
        } else {
            self.current + 1
        }
    }

    /// *Ignorer l'enregistrement* (Ctrl+T, FND-05 §2.1): omit multiple
    /// with n = 1. Nothing on an empty set.
    pub fn omit(&mut self) {
        let _ = self.omit_multiple(1);
    }

    /// *Ignorer enregistrements suivants* (FND-05 §2.2): omits `n` records
    /// from the current one, which is then the next remaining record, or
    /// the last one. The sort state is kept, even with « Conserver l'ordre
    /// de tri » off. 0 omits nothing, with no alert (v1.1 §2.6).
    pub fn omit_multiple(&mut self, n: usize) -> Result<(), OmitError> {
        let max = self.records.len().saturating_sub(self.current);
        if n == 0 {
            return Ok(());
        }
        if n > max {
            return Err(OmitError::OutOfRange { max });
        }
        self.records.drain(self.current..self.current + n);
        self.current = self.current.min(self.records.len().saturating_sub(1));
        Ok(())
    }

    /// *Afficher enreg. ignorés uniq.* (FND-05 §2.3): the table's other
    /// records, in creation order, unsorted, on the first one.
    pub fn show_omitted<T: Table + ?Sized>(&mut self, table: &T) {
        let found: std::collections::HashSet<_> = self.records.iter().copied().collect();
        let mut rest = table.records();
        rest.retain(|r| !found.contains(r));
        self.replace(rest);
    }

    /// *Afficher tous les enregistrements* (FND-05 §2.4): creation order,
    /// unsorted; the current record stays the same record (the first one
    /// when there was none).
    pub fn show_all<T: Table + ?Sized>(&mut self, table: &T) {
        let cur = self.current_record();
        self.records = table.records();
        self.follow(cur);
        self.state = SortState::Unsorted;
    }

    /// Goes to record number `n` (1-based).
    pub fn goto(&mut self, n: usize) {
        self.current = n.clamp(1, self.records.len().max(1)) - 1;
    }

    /// *Trier*: the current record stays the same record.
    pub fn sort<T: Table + ?Sized>(
        &mut self,
        table: &T,
        ctx: &dyn SortContext,
        spec: SortSpec,
    ) -> Result<(), SortError> {
        let cur = self.current_record();
        self.records = sort(table, ctx, &self.records, &spec)?;
        self.follow(cur);
        self.state = SortState::Sorted;
        self.spec = Some(spec);
        Ok(())
    }

    /// *Annuler tri*: creation order.
    pub fn unsort<T: Table + ?Sized>(&mut self, table: &T) {
        let cur = self.current_record();
        let all = table.records();
        let pos = |id: &RecordId| all.iter().position(|a| a == id);
        self.records.sort_by_key(pos);
        self.follow(cur);
        self.state = SortState::Unsorted;
    }

    /// A find or *Modifier la dernière recherche* run again: a new,
    /// unsorted found set on its first record (the sort stays for the
    /// dialog).
    pub fn replace(&mut self, records: Vec<RecordId>) {
        self.records = records;
        self.current = 0;
        self.state = SortState::Unsorted;
    }

    /// The current record was changed and committed: re-placed when the
    /// sort is kept, else left in place (state 2).
    pub fn changed<T: Table + ?Sized>(
        &mut self,
        table: &T,
        ctx: &dyn SortContext,
    ) -> Result<(), SortError> {
        match (&self.spec, self.state) {
            (_, SortState::Unsorted) | (None, _) => Ok(()),
            (Some(s), _) if !s.keep_sorted => {
                self.state = SortState::PartlySorted;
                Ok(())
            }
            (Some(s), _) => {
                let s = s.clone();
                self.sort(table, ctx, s)
            }
        }
    }

    /// A new record `id` was committed; it becomes the current record.
    /// Unsorted: last. Sort kept: at its place. Otherwise right after the
    /// current record (state 2).
    pub fn created<T: Table + ?Sized>(
        &mut self,
        table: &T,
        ctx: &dyn SortContext,
        id: RecordId,
    ) -> Result<(), SortError> {
        match (&self.spec, self.state) {
            (_, SortState::Unsorted) | (None, _) => {
                self.records.push(id);
                self.current = self.records.len() - 1;
                Ok(())
            }
            (Some(s), _) if !s.keep_sorted => {
                let at = (self.current + 1).min(self.records.len());
                self.records.insert(at, id);
                self.current = at;
                self.state = SortState::PartlySorted;
                Ok(())
            }
            (Some(s), _) => {
                let s = s.clone();
                self.records.push(id);
                self.current = self.records.len() - 1;
                self.sort(table, ctx, s)
            }
        }
    }

    fn follow(&mut self, cur: Option<RecordId>) {
        self.current = cur
            .and_then(|c| self.records.iter().position(|&r| r == c))
            .unwrap_or(0);
    }
}
