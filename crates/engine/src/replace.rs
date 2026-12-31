//! Edit › Find/Replace and Records › Replace Field Contents.
//!
//! Find/Replace looks for text in the values of a record's fields, as their
//! edit boxes show them (the fields of the layout, in their order), across the current record
//! or every record of the found set, with FileMaker's options: match case,
//! whole words only, and the direction (forward, backward, all = wrap
//! around). Replace Field Contents sets one field of every record of the
//! found set to a value, a serial number or a calculation.

use std::ops::Range;

use fmp12::schema::{DataType, FieldKind};

use crate::{Database, FoundSet};

/// What Find/Replace looks for.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FindReplace {
    pub find: String,
    pub replace: String,
    pub match_case: bool,
    pub whole_word: bool,
}

/// Search direction of Find Next.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Direction {
    Forward,
    Backward,
    /// Forward, starting again from the first record after the last one.
    #[default]
    All,
}

/// A match: position in the searched records, field, byte range in its text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hit {
    pub pos: usize,
    pub field: u32,
    pub range: Range<usize>,
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

impl FindReplace {
    /// Byte ranges of the non-overlapping matches in `text`.
    pub fn matches(&self, text: &str) -> Vec<Range<usize>> {
        let pat: Vec<char> = self.find.chars().collect();
        if pat.is_empty() {
            return Vec::new();
        }
        let same =
            |a: char, b: char| a == b || !self.match_case && a.to_lowercase().eq(b.to_lowercase());
        let mut out = Vec::new();
        let mut from = 0;
        for (i, _) in text.char_indices() {
            if i < from {
                continue;
            }
            let mut end = i;
            let mut chars = text[i..].chars();
            let ok = pat.iter().all(|&p| match chars.next() {
                Some(c) if same(c, p) => {
                    end += c.len_utf8();
                    true
                }
                _ => false,
            });
            if !ok {
                continue;
            }
            if self.whole_word {
                let before = text[..i].chars().next_back().is_some_and(is_word);
                let after = text[end..].chars().next().is_some_and(is_word);
                if before || after {
                    continue;
                }
            }
            out.push(i..end);
            from = end;
        }
        out
    }

    /// `text` with every match replaced, and the number of matches.
    pub fn replace_in(&self, text: &str) -> (String, usize) {
        let m = self.matches(text);
        let mut out = String::with_capacity(text.len());
        let mut last = 0;
        for r in &m {
            out.push_str(&text[last..r.start]);
            out.push_str(&self.replace);
            last = r.end;
        }
        out.push_str(&text[last..]);
        (out, m.len())
    }
}

/// Whether `field` of `table` has a text to search: not a container, whose
/// stored text names its file.
fn has_text(db: &Database, table: u32, field: u32) -> bool {
    let f = db.table(table).and_then(|t| t.field(field));
    f.is_some_and(|f| f.data_type != DataType::Container)
}

/// Whether serial numbers can go in `field` of `table`: a text or number
/// field (REC-D4 R13; 406 otherwise).
pub fn takes_serials(db: &Database, table: u32, field: u32) -> bool {
    let f = db.table(table).and_then(|t| t.field(field));
    f.is_some_and(|f| matches!(f.data_type, DataType::Text | DataType::Number))
}

/// How many fields of `records` Replace All leaves with a match because
/// they are set to prohibit their modification (APP-D2 R13).
pub fn prohibited_hits(
    db: &Database,
    table: u32,
    records: &[usize],
    fields: &[u32],
    fr: &FindReplace,
) -> usize {
    let mut fields = fields.to_vec();
    fields.retain(|f| db.entry_prohibited(table, *f));
    let hits = hits(db, table, records, &fields, fr);
    let mut at: Vec<(usize, u32)> = hits.iter().map(|h| (h.pos, h.field)).collect();
    at.dedup();
    at.len()
}

/// The fields of `fields` Find/Replace can search and replace in: normal
/// (not calculated or summary) fields of `table` that have a text.
fn searchable(db: &Database, table: u32, fields: &[u32]) -> Vec<u32> {
    let Some(t) = db.table(table) else {
        return Vec::new();
    };
    fields
        .iter()
        .copied()
        .filter(|f| t.field(*f).is_some_and(|f| f.kind == FieldKind::Normal))
        .filter(|f| has_text(db, table, *f))
        .collect()
}

fn stored(db: &Database, table: u32, record: usize, field: u32) -> &str {
    db.table(table)
        .and_then(|t| t.records.get(record)?.values.get(&field))
        .map_or("", |s| s.as_str())
}

/// Every match in `records` (indexes into the table), in search order:
/// record, then field, then position.
pub fn hits(
    db: &Database,
    table: u32,
    records: &[usize],
    fields: &[u32],
    fr: &FindReplace,
) -> Vec<Hit> {
    hits_by(
        db,
        table,
        records,
        &searchable(db, table, fields),
        fr,
        false,
    )
}

/// The text searched in a field, as its edit box shows it; with `shown`, the
/// value of a calculation or summary (APP-12 §2.3: fields that cannot be
/// modified are searched too).
pub fn text_of(db: &Database, table: u32, record: usize, field: u32, shown: bool) -> String {
    let normal = db
        .table(table)
        .and_then(|t| t.field(field))
        .is_none_or(|f| f.kind == FieldKind::Normal);
    if normal || !shown {
        db.edit_text(table, field, stored(db, table, record, field))
    } else {
        db.plain_text(&db.number_kept(table, record, field, 1, None))
    }
}

fn hits_by(
    db: &Database,
    table: u32,
    records: &[usize],
    fields: &[u32],
    fr: &FindReplace,
    shown: bool,
) -> Vec<Hit> {
    let mut out = Vec::new();
    for (pos, &r) in records.iter().enumerate() {
        for &f in fields.iter().filter(|&&f| db.can_see(table, r, f)) {
            for range in fr.matches(&text_of(db, table, r, f, shown)) {
                out.push(Hit {
                    pos,
                    field: f,
                    range,
                });
            }
        }
    }
    out
}

/// Find Next: the match after `after` (or before it, backward); from the
/// start (or end) when `after` is `None`. `All` wraps around.
/// ponytail: rescans every record per call; fine for found sets of a few
/// thousand records, keep a cursor if that ever shows.
pub fn find_next(
    db: &Database,
    table: u32,
    records: &[usize],
    fields: &[u32],
    fr: &FindReplace,
    after: Option<&Hit>,
    dir: Direction,
) -> Option<Hit> {
    next_of(hits(db, table, records, fields, fr), fields, after, dir)
}

/// Edit › Find/Replace (APP-12 §2.3): like [`find_next`], also in the
/// fields that cannot be modified (calculations, summaries), in the order
/// of `fields`.
pub fn find_next_any(
    db: &Database,
    table: u32,
    records: &[usize],
    fields: &[u32],
    fr: &FindReplace,
    after: Option<&Hit>,
    dir: Direction,
) -> Option<Hit> {
    let mut texts = fields.to_vec();
    texts.retain(|f| has_text(db, table, *f));
    let all = hits_by(db, table, records, &texts, fr, true);
    next_of(all, fields, after, dir)
}

fn next_of(all: Vec<Hit>, fields: &[u32], after: Option<&Hit>, dir: Direction) -> Option<Hit> {
    let order = |h: &Hit| {
        let fi = fields
            .iter()
            .position(|f| *f == h.field)
            .unwrap_or(fields.len());
        (h.pos, fi, h.range.start)
    };
    let Some(a) = after else {
        return match dir {
            Direction::Backward => all.last().cloned(),
            _ => all.first().cloned(),
        };
    };
    let key = order(a);
    match dir {
        Direction::Backward => all.iter().rev().find(|h| order(h) < key).cloned(),
        Direction::Forward => all.iter().find(|h| order(h) > key).cloned(),
        Direction::All => all.iter().find(|h| order(h) > key).or(all.first()).cloned(),
    }
}

/// Replace: replaces the text of one match (if it still matches) and
/// returns whether it did. Not in a container, nor in a field set to
/// prohibit its modification (201, APP-D2 R28).
pub fn replace_hit(
    db: &mut Database,
    table: u32,
    records: &[usize],
    fr: &FindReplace,
    hit: &Hit,
) -> bool {
    let Some(&r) = records.get(hit.pos) else {
        return false;
    };
    if db.foreign(table).is_some() || !has_text(db, table, hit.field) {
        return false;
    }
    if db.entry_prohibited(table, hit.field) {
        db.access.denied = Some(crate::FIELD_DENIED);
        return false;
    }
    if db.refuse_edit(table, r, &[hit.field]) {
        return false;
    }
    let was = stored(db, table, r, hit.field).to_string();
    let text = db.edit_text(table, hit.field, &was);
    if !fr.matches(&text).contains(&hit.range) {
        return false;
    }
    let mut new = text[..hit.range.start].to_string();
    new.push_str(&fr.replace);
    new.push_str(&text[hit.range.end..]);
    // What the system's form does not read as a date replaces nothing.
    let Ok(new) = db.retyped(table, hit.field, &was, &new) else {
        return false;
    };
    if was == text {
        restyle(
            db,
            table,
            r,
            hit.field,
            std::slice::from_ref(&hit.range),
            &fr.replace,
        );
    }
    db.set_values(table, r, &[(hit.field, new)]);
    db.visit(table, r);
    true
}

/// APP-12 §4: `with`, about to replace the ranges `hits` of a value, takes
/// the run style of the text it replaces, match by match (APP-11 runs,
/// spliced here so that `set_values` finds them fitted).
// ponytail: walks the whole text for each match of a styled value; splice
// them all at once if long styled texts get slow.
fn restyle(
    db: &mut Database,
    table: u32,
    record: usize,
    key: u32,
    hits: &[Range<usize>],
    with: &str,
) {
    let t = db.tables.iter_mut().find(|t| t.id == table);
    let Some((t, mut s)) = t.and_then(|t| t.styled(record, key).map(|s| (t, s))) else {
        return;
    };
    for hit in hits.iter().rev() {
        let a = s.text[..hit.start].chars().count();
        let b = a + s.text[hit.clone()].chars().count();
        s.splice(a..b, with.chars().count());
        s.text.replace_range(hit.clone(), with);
    }
    t.set_styled(record, key, Some(s));
}

/// Replace All over `records`: returns the number of replacements. The
/// fields set to prohibit their modification are left alone
/// ([`prohibited_hits`]).
pub fn replace_all(
    db: &mut Database,
    table: u32,
    records: &[usize],
    fields: &[u32],
    fr: &FindReplace,
) -> usize {
    if db.foreign(table).is_some() {
        return 0;
    }
    let mut fields = searchable(db, table, fields);
    fields.retain(|f| !db.entry_prohibited(table, *f));
    let mut n = 0;
    for &r in records {
        let mut changes: Vec<(u32, String)> = Vec::new();
        let mut styled = Vec::new();
        for &f in &fields {
            // Not even whether a hidden value matched.
            if !db.can_see(table, r, f) {
                continue;
            }
            let was = stored(db, table, r, f);
            let text = db.edit_text(table, f, was);
            let (new, k) = fr.replace_in(&text);
            if k == 0 {
                continue;
            }
            let Ok(new) = db.retyped(table, f, was, &new) else {
                continue;
            };
            let same = was == text;
            if !db.refuse_edit(table, r, &[f]) {
                n += k;
                changes.push((f, new));
                if same {
                    styled.push((f, fr.matches(&text)));
                }
            }
        }
        for (f, hits) in styled {
            restyle(db, table, r, f, &hits, &fr.replace);
        }
        if !changes.is_empty() {
            db.set_values(table, r, &changes);
            db.visit(table, r);
        }
    }
    n
}

/// What Replace Field Contents puts in the field.
#[derive(Debug, Clone, PartialEq)]
pub enum ReplaceWith {
    /// "Replace with current contents": the same text in every record.
    Value(String),
    /// The same calculated value in every record, with its styles.
    Result(calc::Value),
    /// "Replace with serial numbers": `initial` (its trailing number is
    /// counted up, prefixes and leading zeros kept), then `increment`.
    /// `update_entry` also sets the field's next auto-enter serial.
    Serial {
        initial: String,
        increment: i64,
        update_entry: bool,
    },
    /// "Replace with calculated result": calculation source text evaluated
    /// for each record from occurrence `to`.
    Calc { source: String, to: u32 },
}

/// `initial` counted up by `n`: the last run of digits changes, keeping
/// its width (`INV009` + 1 = `INV010`); text without digits gets the
/// number appended.
pub fn serial_add(initial: &str, n: i64) -> String {
    let b = initial.as_bytes();
    let Some(last) = b.iter().rposition(u8::is_ascii_digit) else {
        return format!("{initial}{n}");
    };
    let end = last + 1;
    let start = b[..end]
        .iter()
        .rposition(|c| !c.is_ascii_digit())
        .map_or(0, |i| i + 1);
    let digits = end - start;
    let base: i64 = initial[start..end].parse().unwrap_or(0);
    let v = base + n;
    let width = if v < 0 { digits + 1 } else { digits };
    format!(
        "{}{:0width$}{}",
        &initial[..start],
        v,
        &initial[end..],
        width = width
    )
}

/// The records Replace Field Contents changes in a field of occurrence `to`,
/// for the found set `found` of the layout's occurrence `from`: its own, or
/// every one related to them, once, in that order (LAY-02 §2.12); each with
/// the found record it is reached from.
pub fn replaced_records(db: &Database, from: u32, found: &[usize], to: u32) -> Vec<(usize, usize)> {
    if db.same_record(from, to) {
        return found.iter().map(|&r| (r, r)).collect();
    }
    let mut seen = std::collections::HashSet::new();
    let related = |&p: &usize| db.related(from, p, to).into_iter().map(move |r| (p, r));
    let all = found.iter().flat_map(related);
    all.filter(|x| seen.insert(x.1)).collect()
}

/// [`replace_field_contents`] on a layout on occurrence `from`, in value key
/// `field` of occurrence `to`, over `records` ([`replaced_records`]).
/// 🔸 A calculation sees each related record as the active portal row.
/// `found`: the found set of the layout's table.
pub fn replace_from_layout(
    db: &mut Database,
    from: u32,
    found: FoundSet,
    records: &[(usize, usize)],
    (to, field): (u32, u32),
    with: &ReplaceWith,
    auto_enter: bool,
) -> Result<usize, String> {
    let table = |o| db.table_of(o).map(|t| t.id).ok_or("no such table");
    let (home, table) = (table(from)?, table(to)?);
    let own = db.same_record(from, to);
    if let (ReplaceWith::Calc { source, to: seen }, false) = (with, own) {
        let mut n = 0;
        for &(p, r) in records {
            db.windows.portal_row = Some((to, r));
            let v = calculated(db, source, (home, *seen), p, Some(found));
            db.windows.portal_row = None;
            let with = ReplaceWith::Result(v);
            n += replace_field_contents(db, table, &[r], field, &with, auto_enter)?;
        }
        return Ok(n);
    }
    let records: Vec<usize> = records.iter().map(|x| x.1).collect();
    replace_seen(db, table, &records, field, with, auto_enter, Some(found))
}

/// The calculation `source` for `record`, as a window showing `found` sees
/// it (CAL-17 §2.8, SCR-13 V03).
fn calculated(
    db: &Database,
    source: &str,
    (table, to): (u32, u32),
    record: usize,
    found: Option<FoundSet>,
) -> calc::Value {
    let scope = crate::Scope {
        found,
        self_value: None,
    };
    db.eval_source_in(source, table, to, Some(record), &scope)
        .unwrap_or_else(|_| calc::Value::text("?"))
}

/// Replace Field Contents over `records` (indexes into `table`), in value
/// key `field` ([`crate::rep_key`]: a field, or one repetition). With
/// `auto_enter` ("Perform auto-enter options while replacing"), lookups
/// and modification stamps follow the change, as in data entry. Returns
/// the number of records changed, or why nothing was done.
pub fn replace_field_contents(
    db: &mut Database,
    table: u32,
    records: &[usize],
    field: u32,
    with: &ReplaceWith,
    auto_enter: bool,
) -> Result<usize, String> {
    replace_seen(db, table, records, field, with, auto_enter, None)
}

/// [`replace_field_contents`], a calculation seeing the found set `found`.
fn replace_seen(
    db: &mut Database,
    table: u32,
    records: &[usize],
    field: u32,
    with: &ReplaceWith,
    auto_enter: bool,
    found: Option<FoundSet>,
) -> Result<usize, String> {
    let f = db
        .table(table)
        .and_then(|t| t.field(crate::split_rep_key(field).0))
        .ok_or("no such field")?;
    if f.kind != FieldKind::Normal {
        return Err(format!("{:?} is not a field you can replace", f.name));
    }
    if matches!(with, ReplaceWith::Serial { .. }) && !takes_serials(db, table, f.id) {
        return Err(format!("{:?} cannot take serial numbers", f.name));
    }
    let foreign = db.foreign(table).is_some();
    // ponytail: the text of a file is no file: containers one by one there.
    let file = f.data_type == DataType::Container;
    if foreign && (file || db.origin_of(table).is_none()) {
        db.access.denied = Some(crate::FIELD_DENIED);
        return Err(crate::DENIED_MESSAGE.into());
    }
    let global = f.def.global();
    let mut n = 0;
    for (i, &r) in records.iter().enumerate() {
        if db.refuse_edit(table, r, &[field]) {
            // FileMaker 26: 201 for a hidden record, the others changed.
            if !db.can(crate::Action::View, table, Some(r)) {
                db.access.denied = Some(crate::FIELD_DENIED);
            }
            continue;
        }
        n += 1;
        // (A calculated value has its own styles, CAL-11 §2.8.)
        let (v, result) = match with {
            ReplaceWith::Value(s) => (s.clone(), None),
            ReplaceWith::Serial {
                initial, increment, ..
            } => (serial_add(initial, increment * i as i64), None),
            ReplaceWith::Result(v) => (String::new(), Some(v.clone())),
            ReplaceWith::Calc { source, to } => {
                let v = calculated(db, source, (table, *to), r, found);
                (String::new(), Some(v))
            }
        };
        let v = match &result {
            Some(v) => db.store_value(table, crate::split_rep_key(field).0, v),
            None => v,
        };
        db.set_values_with(table, r, &[(field, v)], auto_enter);
        if let Some(v) = &result {
            db.store_styles(table, r, field, v);
        }
        // CAL-33 v1.2 §2.4: each record replaced counts one modification,
        // even when its value is unchanged; a global field counts none.
        // (Another file's, when that file is written.)
        if !global && !foreign {
            db.commit_record(table, r);
        }
    }
    if let ReplaceWith::Serial {
        initial,
        increment,
        update_entry: true,
    } = with
        && n > 0
    {
        let next = serial_add(initial, increment * records.len() as i64);
        db.set_next_serial(table, crate::split_rep_key(field).0, next);
    }
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{AMOUNT, CITY, NAME, NOTE, T, sample};

    fn fr(find: &str, replace: &str) -> FindReplace {
        FindReplace {
            find: find.into(),
            replace: replace.into(),
            ..Default::default()
        }
    }

    #[test]
    fn matching_options() {
        let mut f = fr("rome", "");
        assert_eq!(f.matches("Rome, rome, Romeo"), vec![0..4, 6..10, 12..16]);
        f.whole_word = true;
        assert_eq!(f.matches("Rome, rome, Romeo"), vec![0..4, 6..10]);
        f.match_case = true;
        assert_eq!(f.matches("Rome, rome, Romeo"), vec![6..10]);
        assert_eq!(fr("aa", "").matches("aaaa"), vec![0..2, 2..4]);
        assert_eq!(fr("é", "").matches("ÉTÉ"), vec![0..2, 3..5]);
        assert_eq!(fr("o", "0").replace_in("foo bar"), ("f00 bar".into(), 2));
    }

    #[test]
    fn find_next_and_replace() {
        let mut db = sample();
        let recs: Vec<usize> = (0..5).collect();
        let fields = [NAME, CITY, NOTE];
        let q = fr("rome", "Milan");
        let h = find_next(&db, T, &recs, &fields, &q, None, Direction::All);
        assert_eq!(h.as_ref().map(|h| (h.pos, h.field)), Some((0, CITY)));
        let h2 = find_next(&db, T, &recs, &fields, &q, h.as_ref(), Direction::All);
        assert_eq!(h2.as_ref().map(|h| h.pos), Some(2));
        // Backward from the second match is the first; All wraps around.
        let b = find_next(&db, T, &recs, &fields, &q, h2.as_ref(), Direction::Backward);
        assert_eq!(b, h);
        let last = Hit {
            pos: 4,
            field: CITY,
            range: 0..4,
        };
        assert_eq!(
            find_next(&db, T, &recs, &fields, &q, Some(&last), Direction::Forward),
            None
        );
        assert_eq!(
            find_next(&db, T, &recs, &fields, &q, Some(&last), Direction::All),
            h
        );
        let Some(h) = h else { panic!("no hit") };
        assert!(replace_hit(&mut db, T, &recs, &q, &h));
        assert!(!replace_hit(&mut db, T, &recs, &q, &h));
        assert_eq!(db.value(T, 0, CITY).to_text(), "Milan");
        // Replace All over the found set (records 2 and 4 still say Rome).
        assert_eq!(replace_all(&mut db, T, &recs, &fields, &q), 2);
        assert_eq!(db.value(T, 4, CITY).to_text(), "Milan");
        // Current record only.
        let q = fr("line", "row");
        assert_eq!(replace_all(&mut db, T, &[0], &fields, &q), 2);
        assert_eq!(db.value(T, 0, NOTE).to_text(), "row 1\rrow 2");
    }

    /// APP-12 §2.3: Edit › Find/Replace also searches a calculation, in
    /// the order of the fields given; the step's `find_next` does not.
    #[test]
    fn find_next_any_searches_calculations() {
        let mut db = sample();
        let mut c = crate::tests::field(6, "Tag", 1, 1);
        c.kind = FieldKind::Calculated;
        c.calc = Some("${Name} & \"zz\"".into());
        db.tables[0].fields.push(c);
        let recs: Vec<usize> = (0..5).collect();
        let q = fr("zz", "");
        assert_eq!(
            find_next(&db, T, &recs, &[6, NAME], &q, None, Direction::All),
            None
        );
        let h = find_next_any(&db, T, &recs, &[6, NAME], &q, None, Direction::All);
        assert_eq!(
            h.as_ref().map(|h| (h.pos, h.field, h.range.clone())),
            Some((0, 6, 3..5))
        );
        let h2 = find_next_any(&db, T, &recs, &[6, NAME], &q, h.as_ref(), Direction::All);
        assert_eq!(h2.map(|h| h.pos), Some(1));
    }

    #[test]
    fn serial_numbers() {
        assert_eq!(serial_add("1", 4), "5");
        assert_eq!(serial_add("INV009", 1), "INV010");
        assert_eq!(serial_add("A-07-x", 3), "A-10-x");
        assert_eq!(serial_add("abc", 2), "abc2");
    }

    #[test]
    fn replace_counts_one_modification_per_record() {
        // CAL-33 v1.2 §2.4: one per record replaced, even with the value
        // it had; a global field counts none.
        let mut db = sample();
        let city = db.value(T, 0, CITY).to_text();
        let with = ReplaceWith::Value(city);
        assert_eq!(
            replace_field_contents(&mut db, T, &[0], CITY, &with, false),
            Ok(1)
        );
        assert_eq!(db.tables[0].records[0].modifications, 1);
        let with = ReplaceWith::Value("rp".into());
        replace_field_contents(&mut db, T, &[0, 1], CITY, &with, true).ok();
        assert_eq!(db.tables[0].records[0].modifications, 2);
        assert_eq!(db.tables[0].records[1].modifications, 1);
        let g = db.tables[0]
            .fields
            .iter()
            .position(|f| f.id == CITY)
            .unwrap();
        let mut o = db.tables[0].fields[g]
            .def
            .store_options()
            .with_global(true)
            .bytes()
            .to_vec();
        o.splice(
            0..0,
            db.tables[0].fields[g].def.options[..2].iter().copied(),
        );
        db.tables[0].fields[g].def.options = o;
        assert!(db.tables[0].fields[g].def.global());
        replace_field_contents(&mut db, T, &[0], CITY, &with, false).ok();
        assert_eq!(db.tables[0].records[0].modifications, 2);
    }

    #[test]
    fn replace_field_contents_modes() {
        let mut db = sample();
        let recs = [0, 2, 4];
        let n = replace_field_contents(
            &mut db,
            T,
            &recs,
            AMOUNT,
            &ReplaceWith::Serial {
                initial: "100".into(),
                increment: 10,
                update_entry: true,
            },
            true,
        );
        assert_eq!(n, Ok(3));
        let got: Vec<String> = (0..5).map(|r| db.value(T, r, AMOUNT).to_text()).collect();
        assert_eq!(got, ["100", "20", "110", "40", "120"]);
        replace_field_contents(
            &mut db,
            T,
            &[1],
            CITY,
            &ReplaceWith::Value("Nice".into()),
            true,
        )
        .ok();
        assert_eq!(db.value(T, 1, CITY).to_text(), "Nice");
        replace_field_contents(
            &mut db,
            T,
            &[0, 1],
            CITY,
            &ReplaceWith::Calc {
                source: "Upper ( Name ) & \"!\"".into(),
                to: T,
            },
            false,
        )
        .ok();
        assert_eq!(db.value(T, 0, CITY).to_text(), "ADA!");
    }
}
