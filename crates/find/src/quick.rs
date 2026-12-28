//! FND-07 v1.0: Quick Find (*Exécuter une recherche rapide*).
//!
//! [`quick_find`] splits the text into words (a `"…"` is one phrase) and
//! finds, in the **whole table**, the records where **every word matches
//! at least one** of the given fields (§2.3). Per field type:
//!
//! - **text:** the word's own words (REC-03a rule, through the field's
//!   index language) must start a run of field words, the last one as a
//!   prefix (`dup` finds `Dupont`, not `pont`; `élève` = `eleve`).
//!   Operators are literal: a character the word rule drops (`*`, `=`,
//!   `?`, `>`) is a one-character word of its own, on both sides, so `*`
//!   finds `test*`, `x?y` finds `x?y` and `=jean` finds nothing (choice:
//!   the vectors need these characters kept, the FND-01 rule drops them);
//! - **number:** the word's numeric value (CAL-02, non-digits ignored, so
//!   `>15` is 15), by equality;
//! - **date:** the word as an FND-01/02 date criterion (`2020` the year,
//!   `15/01/2020` the day); a `,` separates like `/` (`1,5` = 1 May of
//!   the current year, Q07);
//! - **time, timestamp:** nothing (🔸 §2.3 rule 7, `08:30:00` finds
//!   nothing although two timestamps hold it).
//!
//! A phrase is matched on text fields only (choice: no vector puts one on
//! a number or a date). A field `occurrence::field` matches through the
//! related records of the [`FindContext`] (FND-03). Unknown and global
//! fields are skipped (🔸 §5).
//!
//! Errors: an empty text is alert R ([`FindError::EmptyRequest`], 400),
//! no match is [`FindError::NoRecords`] (401). In both cases a script's
//! found set stays as it was (§2.4); unlike a Perform Find, 401 keeps it
//! too, so the caller must not apply [`FindError::keeps_found_set`].

use super::{
    Class, Cond, Env, FieldType, FindContext, FindError, Language, RecordId, Scalar, Table,
    chars_of, class_of, key, word_ranges,
};

/// A quick-find word: its own words in one language, or a value.
enum Matcher {
    Never,
    Words(Vec<QWord>),
    Value(Cond),
}

/// A word of a text, or a dropped character kept as a word.
#[derive(Debug)]
struct QWord {
    chars: Vec<char>,
    key: Vec<u8>,
    punct: bool,
}

/// The words of `text` (REC-03a), plus each character the rule drops
/// (not a space) as a word of its own, in order.
fn words(text: &str, lang: Language) -> Vec<QWord> {
    let chars = chars_of(text, lang);
    let classes: Vec<Class> = chars.iter().map(|&c| class_of(c)).collect();
    let mut ranges = word_ranges(&classes, lang).into_iter().peekable();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if let Some(r) = ranges.next_if(|r| r.start == i) {
            let w = chars[r.clone()].to_vec();
            out.push(QWord {
                key: key(lang, &w.iter().collect::<String>()),
                chars: w,
                punct: false,
            });
            i = r.end;
            continue;
        }
        if let Class::Punct(c) = classes[i] {
            out.push(QWord {
                chars: vec![c],
                key: Vec::new(),
                punct: true,
            });
        }
        i += 1;
    }
    out
}

fn word_hit(p: &QWord, w: &QWord, prefix: bool) -> bool {
    match (p.punct, w.punct) {
        (true, true) => p.chars == w.chars,
        (false, false) if !p.key.is_empty() => {
            if prefix {
                w.key.starts_with(&p.key)
            } else {
                w.key == p.key
            }
        }
        _ => false,
    }
}

/// `p` matches a run of `field` words, the last as a prefix.
fn run_hit(p: &[QWord], field: &[QWord]) -> bool {
    p.len() <= field.len()
        && field.windows(p.len()).any(|run| {
            run.iter()
                .zip(p)
                .enumerate()
                .all(|(j, (w, q))| word_hit(q, w, j + 1 == p.len()))
        })
}

/// The text's words; `true` for a `"…"` phrase. An unbalanced last quote
/// is dropped (as FND-01 §2.2).
fn tokens(text: &str) -> Vec<(String, bool)> {
    let segs: Vec<&str> = text.split('"').collect();
    let last = segs.len() - 1;
    let mut out = Vec::new();
    for (i, s) in segs.iter().enumerate() {
        if i % 2 == 1 && i != last {
            if !s.trim().is_empty() {
                out.push((s.trim().to_string(), true));
            }
        } else {
            out.extend(s.split_whitespace().map(|w| (w.to_string(), false)));
        }
    }
    out
}

impl Env {
    fn quick(&self, ty: FieldType, lang: Language, tok: &str, phrase: bool) -> Matcher {
        let one = |s: Scalar| Matcher::Value(Cond::In(Some(s.clone()), Some(s)));
        match ty {
            FieldType::Text => match words(tok, lang) {
                w if w.is_empty() => Matcher::Never,
                w => Matcher::Words(w),
            },
            _ if phrase => Matcher::Never,
            FieldType::Number => match cal02::text_to_number(tok, &self.num) {
                Ok(Some(n)) => one(Scalar::Num(n)),
                _ => Matcher::Never,
            },
            FieldType::Date => match self.date_period(&tok.replace(',', "/")) {
                Ok((lo, hi)) => Matcher::Value(Cond::In(
                    Some(Scalar::Int(lo.into())),
                    Some(Scalar::Int(hi.into())),
                )),
                Err(()) => Matcher::Never,
            },
            FieldType::Time | FieldType::Timestamp => Matcher::Never,
        }
    }

    fn quick_hit(&self, m: &Matcher, ty: FieldType, lang: Language, raw: &str) -> bool {
        match m {
            Matcher::Never => false,
            Matcher::Words(p) => run_hit(p, &words(raw, lang)),
            Matcher::Value(c) => self.scalar(ty, raw).is_some_and(|v| c.holds(&v)),
        }
    }
}

/// One quick-find field, resolved: its table, name, type, language, and
/// a matcher per text word.
struct QField<'a> {
    occurrence: Option<&'a str>,
    table: &'a dyn Table,
    name: &'a str,
    ty: FieldType,
    lang: Language,
    matchers: Vec<Matcher>,
}

/// FND-07 §2.3: the records of `table` (creation order) where every word
/// of `text` matches one of `fields` (names, or `occurrence::field`
/// through `ctx`). `today` (a day serial) completes partial dates.
pub fn quick_find(
    table: &dyn Table,
    ctx: &dyn FindContext,
    fields: &[&str],
    text: &str,
    today: i64,
) -> Result<Vec<RecordId>, FindError> {
    let toks = tokens(text);
    if toks.is_empty() {
        return Err(FindError::EmptyRequest);
    }
    let env = Env::new(table, today);
    let mut qf = Vec::new();
    for f in fields {
        let (occurrence, t, name) = match f.split_once("::") {
            Some((o, n)) => match ctx.occurrence(o) {
                Some(t) => (Some(o), t, n),
                None => continue,
            },
            None => (None, table, *f),
        };
        let Some((ty, lang)) = t.field(name).filter(|_| !t.global(name)) else {
            continue;
        };
        let matchers = toks
            .iter()
            .map(|(s, phrase)| env.quick(ty, lang, s, *phrase))
            .collect();
        qf.push(QField {
            occurrence,
            table: t,
            name,
            ty,
            lang,
            matchers,
        });
    }
    let hit = |f: &QField, k: usize, id: RecordId| {
        let m = &f.matchers[k];
        // Any repetition, as a find does.
        let one = |r: RecordId| {
            (1..=f.table.repetitions(f.name))
                .any(|n| env.quick_hit(m, f.ty, f.lang, &f.table.repetition(r, f.name, n)))
        };
        match f.occurrence {
            None => one(id),
            Some(o) => ctx.related(id, o).into_iter().any(one),
        }
    };
    let out: Vec<RecordId> = table
        .records()
        .into_iter()
        .filter(|&id| (0..toks.len()).all(|k| qf.iter().any(|f| hit(f, k, id))))
        .collect();
    if out.is_empty() {
        Err(FindError::NoRecords)
    } else {
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_and_words() {
        assert_eq!(
            tokens(r#"a "b c" d"#),
            vec![
                ("a".into(), false),
                ("b c".into(), true),
                ("d".into(), false)
            ]
        );
        assert_eq!(
            tokens(r#"a"b"#),
            vec![("a".into(), false), ("b".into(), false)]
        );
        let w = words("test*", Language::French);
        assert_eq!(w.len(), 2);
        assert!(w[1].punct && w[1].chars == ['*']);
        assert_eq!(words("1,5", Language::French).len(), 1);
    }
}
