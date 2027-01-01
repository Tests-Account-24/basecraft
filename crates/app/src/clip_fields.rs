//! Copied and pasted fields: the options `fmstore::clipboard` does not
//! write, through the schema editor (dependency lists, lookup, messages…).
//!
//! FileMaker's own elements are written where they were observed
//! (`<Serial>` REC-06, `<Lookup>` SCH-03 §2.10). The other options go in an
//! element of BaseCraft's, `<BaseCraft>`, which FileMaker ignores (CLP-D1
//! R13); names, not numbers, so that it can be pasted into another file.

use fmp12::calc::{FileNames, Resolve};
use fmp12::schema::{AutoStamp, Lookup, NoMatch, SummaryOp};
use fmp12::schema_edit::{Editor, FieldSpec, FieldType, StrictType};
use fmstore::clipboard::{Pasted, PastedField, Renamed, comment_calc};
use fmstore::xmlcopy::escape_text as esc;
use fmstore::xmlimport::Element;

const STAMPS: [(&str, AutoStamp); 10] = [
    ("CreationDate", AutoStamp::CreationDate),
    ("CreationTime", AutoStamp::CreationTime),
    ("CreationTimestamp", AutoStamp::CreationTimestamp),
    ("CreationName", AutoStamp::CreationName),
    ("CreationAccountName", AutoStamp::CreationAccountName),
    ("ModificationDate", AutoStamp::ModificationDate),
    ("ModificationTime", AutoStamp::ModificationTime),
    ("ModificationTimestamp", AutoStamp::ModificationTimestamp),
    ("ModificationName", AutoStamp::ModificationName),
    (
        "ModificationAccountName",
        AutoStamp::ModificationAccountName,
    ),
];

const SUMMARIES: [(&str, SummaryOp); 8] = [
    ("Total", SummaryOp::Total),
    ("Average", SummaryOp::Average),
    ("Count", SummaryOp::Count),
    ("Minimum", SummaryOp::Minimum),
    ("Maximum", SummaryOp::Maximum),
    ("StandardDeviation", SummaryOp::StandardDeviation),
    ("FractionOfTotal", SummaryOp::FractionOfTotal),
    ("List", SummaryOp::List),
];

fn word<T: PartialEq>(table: &[(&'static str, T)], v: &T) -> &'static str {
    table.iter().find(|x| x.1 == *v).map_or("", |x| x.0)
}

fn named<T: Copy>(table: &[(&str, T)], name: &str) -> Option<T> {
    table.iter().find(|x| x.0 == name).map(|x| x.1)
}

/// What the file being pasted into calls things, the items of this paste
/// by the names they have in the snippet (CLP-D1 R15).
pub struct PasteNames {
    names: FileNames,
    renamed: Renamed,
}

impl PasteNames {
    pub fn load(file: &fmp12::File, r: &Renamed) -> Result<Self, fmp12::Error> {
        let id = fmp12::store_id;
        Ok(Self {
            names: FileNames::load(file)?,
            renamed: Renamed {
                fields: (r.fields.iter())
                    .map(|((t, f), n)| ((id(*t), id(*f)), n.clone()))
                    .collect(),
                occurrences: (r.occurrences.iter())
                    .map(|(o, n)| (id(*o), n.clone()))
                    .collect(),
                functions: (r.functions.iter())
                    .map(|(f, n)| (id(*f), n.clone()))
                    .collect(),
            },
        })
    }

    fn table_of(&self, to: u32) -> Option<u32> {
        (self.names.occurrences.iter().find(|o| o.id == to)).map(|o| o.base_table)
    }

    fn occurrence_named(&self, name: &str) -> Option<u32> {
        (self.occurrences().into_iter().find(|o| o.1 == name)).map(|o| o.0)
    }

    fn field_named(&self, to: u32, name: &str) -> Option<u32> {
        (self.fields(to).into_iter().find(|f| f.1 == name)).map(|f| f.0)
    }
}

/// `all` with the names `new` gives; an older item of the same name can no
/// longer be meant.
fn with_new<'a>(
    all: Vec<(u32, String)>,
    new: impl Fn(u32) -> Option<&'a String>,
) -> Vec<(u32, String)> {
    let given: std::collections::BTreeSet<String> = (all.iter())
        .filter_map(|(id, _)| Some(new(*id)?.to_lowercase()))
        .collect();
    (all.into_iter())
        .filter_map(|(id, name)| match new(id) {
            Some(n) => Some((id, n.clone())),
            None => (!given.contains(&name.to_lowercase())).then_some((id, name)),
        })
        .collect()
}

impl Resolve for PasteNames {
    fn occurrences(&self) -> Vec<(u32, String)> {
        with_new(self.names.occurrences(), |id| {
            self.renamed.occurrences.get(&id)
        })
    }
    fn fields(&self, to: u32) -> Vec<(u32, String)> {
        let t = self.table_of(to).unwrap_or_default();
        with_new(self.names.fields(to), |id| {
            self.renamed.fields.get(&(t, id))
        })
    }
    fn custom_functions(&self) -> Vec<(u32, String, usize)> {
        let all = self.names.custom_functions();
        let params = |id: u32| all.iter().find(|f| f.0 == id).map_or(0, |f| f.2);
        let short = all.iter().map(|f| (f.0, f.1.clone())).collect();
        (with_new(short, |id| self.renamed.functions.get(&id)).into_iter())
            .map(|(id, n)| (id, n, params(id)))
            .collect()
    }
}

fn formula(tag: &str, text: &str) -> String {
    let text = text.replace("]]>", "]]]]><![CDATA[>");
    format!("<{tag}><![CDATA[{text}]]></{tag}>")
}

/// What field `f` of table `t` adds to its copied `<Field>`: the children
/// of `<AutoEnter>`, then those of `<Field>`. `text`: a formula as the
/// application shows it.
pub fn extra(ed: &Editor, t: u32, f: u32, text: &dyn Fn(&str) -> String) -> (String, String) {
    let Ok(s) = ed.field_spec(t, f) else {
        return (
            String::new(),
            "<BaseCraft lost=\"True\"></BaseCraft>".into(),
        );
    };
    let names = ed.names();
    let occurrence = |id: u32| {
        (names.occurrences.iter().find(|o| o.id == id)).map_or(String::new(), |o| esc(&o.name))
    };
    let field = |to: u32, id: u32| {
        let all = names.fields(to);
        all.iter()
            .find(|x| x.0 == id)
            .map_or(String::new(), |x| esc(&x.1))
    };
    let own = |id: u32| {
        (names.tables.iter().find(|x| x.id == t))
            .and_then(|x| Some(esc(&x.fields.get(&id)?.name)))
            .unwrap_or_default()
    };
    let (mut auto, mut a, mut c) = (String::new(), String::new(), String::new());
    let mut attr = |k: &str, v: &str| a += &format!(" {k}=\"{}\"", esc(v));
    let e = &s.auto_enter;
    if let Some(next) = &e.serial {
        let when = ["OnCreation", "OnCommit"][usize::from(e.serial_on_commit)];
        auto += &format!(
            "<Serial increment=\"{}\" nextValue=\"{}\" generate=\"{when}\"></Serial>",
            e.serial_increment,
            esc(next)
        );
    }
    if let Some(l) = &e.lookup {
        // 🔸 Only `DoNotCopy` was observed: the others are BaseCraft's.
        let none = match &l.no_match {
            NoMatch::DontCopy => "<NoMatchCopyOption value=\"DoNotCopy\"></NoMatchCopyOption>",
            other => {
                let (v, constant) = match other {
                    NoMatch::Lower => ("Lower", ""),
                    NoMatch::Higher => ("Higher", ""),
                    NoMatch::Constant(k) => ("Constant", k.as_str()),
                    NoMatch::DontCopy => ("", ""),
                };
                c += &format!("<NoMatch value=\"{v}\">{}</NoMatch>", esc(constant));
                ""
            }
        };
        auto += &format!(
            "<Lookup><Table id=\"{}\" name=\"{}\"></Table><Field table=\"{}\" id=\"{}\" name=\"{}\"></Field>{none}<CopyEmptyContent value=\"{}\"></CopyEmptyContent></Lookup>",
            l.context,
            occurrence(l.context),
            occurrence(l.from),
            l.field,
            field(l.from, l.field),
            if l.copy_empty { "True" } else { "False" },
        );
    }
    if let Some(st) = &e.stamp {
        attr("value", word(&STAMPS, st));
    }
    if !s.storage.auto_index {
        attr("autoIndex", "False");
    }
    if s.validation.strict == Some(StrictType::TimeOfDay) {
        attr("strict", "TimeOfDay");
    }
    if let Some(vl) = s.validation.value_list {
        let all = ed.value_lists();
        attr(
            "valueList",
            all.iter().find(|l| l.id == vl).map_or("", |l| &l.name),
        );
    }
    if let Some((low, high)) = &s.validation.range {
        attr("from", low);
        attr("to", high);
    }
    for (tag, k) in [
        ("ValidationCalculation", &s.validation.calculation),
        ("Message", &s.validation.message),
    ] {
        if let Some(k) = k {
            c += &formula(tag, &text(k));
        }
    }
    let x = (names.tables.iter().find(|x| x.id == t)).and_then(|x| x.fields.get(&f));
    if x.is_some_and(|x| x.external_storage().is_some()) {
        attr("external", "True");
    }
    match &s.field_type {
        FieldType::Calculated {
            stored, skip_empty, ..
        } => {
            if !stored {
                attr("stored", "False");
            }
            if !skip_empty {
                attr("alwaysEvaluate", "True");
            }
        }
        FieldType::Summary {
            op,
            field,
            running,
            by,
        } => {
            let tf = |b: bool| if b { "True" } else { "False" };
            c += &format!(
                "<Summary operation=\"{}\" field=\"{}\" running=\"{}\" individually=\"{}\"{}></Summary>",
                word(&SUMMARIES, op),
                own(*field),
                tf(*running),
                tf(s.repetitions_individually),
                by.map_or(String::new(), |b| format!(" by=\"{}\"", own(b))),
            );
        }
        FieldType::Normal => {}
    }
    if a.is_empty() && c.is_empty() {
        return (auto, String::new());
    }
    (auto, format!("<BaseCraft{a}>{c}</BaseCraft>"))
}

fn kid<'a>(e: Option<&'a Element>, name: &'a str) -> Option<&'a Element> {
    e?.all(name).next()
}

/// Reads the formulas and the options of the fields `out` made again, with
/// the names the file has now, and gives them through the schema editor.
/// `read`: a pasted formula in the form the compiler takes, `None` when it
/// does not parse. What a field does not get is added to `out.skipped`.
pub fn finish(
    ed: &mut Editor,
    names: &PasteNames,
    out: &mut Pasted,
    read: &dyn Fn(&str) -> Option<String>,
) {
    let fields = std::mem::take(&mut out.fields);
    let mut calculations = vec![];
    for p in &fields {
        let what = format!("field {}", p.source.attr("name").unwrap_or_default());
        let (t, f) = (fmp12::store_id(p.table), fmp12::store_id(p.id));
        let mut lost = vec![];
        let r = finish_one(ed, names, (t, f), p, read, &mut lost);
        out.skipped
            .extend(lost.iter().map(|l| format!("{what}: {l}")));
        match r {
            Ok(Some(spec)) => calculations.push((t, f, spec)),
            Ok(None) => {}
            Err(e) => {
                out.skipped.push(format!("{what}: {e}"));
                // A summary of nothing is no field.
                if p.source.attr("fieldType") == Some("Summary") && ed.delete_field(t, f).is_ok() {
                    let made = (names.names.tables.iter())
                        .find(|x| x.id == t)
                        .and_then(|x| x.fields.get(&f));
                    let at = (out.created.iter())
                        .position(|c| c.0 == "Field" && made.is_some_and(|m| m.name == c.2));
                    if let Some(at) = at {
                        out.created.remove(at);
                    }
                }
            }
        }
    }
    // A calculation is unstored when one it uses is, whichever comes first.
    let stored = |ed: &Editor, t, f| {
        ed.field_spec(t, f)
            .is_ok_and(|s| matches!(s.field_type, FieldType::Calculated { stored: true, .. }))
    };
    let all = calculations.len();
    calculations.retain(|(t, f, _)| stored(ed, *t, *f));
    while calculations.len() != all {
        let before = calculations.len();
        for (t, f, spec) in &calculations {
            let _ = ed.set_field(*t, *f, spec);
        }
        calculations.retain(|(t, f, _)| stored(ed, *t, *f));
        if calculations.len() == before {
            break;
        }
    }
}

/// Field `f` of table `t`, made from `p`: its definition once written when
/// it is a calculation.
fn finish_one(
    ed: &mut Editor,
    names: &PasteNames,
    (t, f): (u32, u32),
    p: &PastedField,
    read: &dyn Fn(&str) -> Option<String>,
    lost: &mut Vec<String>,
) -> Result<Option<FieldSpec>, String> {
    let e = &p.source;
    let (auto, validation) = (kid(Some(e), "AutoEnter"), kid(Some(e), "Validation"));
    let b = kid(Some(e), "BaseCraft");
    let attr = |x: Option<&Element>, k: &str| {
        (x.and_then(|x| x.attr(k)))
            .filter(|v| !v.is_empty())
            .map(String::from)
    };
    let on = |x: Option<&Element>, k: &str| x.and_then(|x| x.attr(k)) == Some("True");
    let calc_of = |x: Option<&Element>| kid(x, "Calculation").map(Element::text);
    // The table's first occurrence, whatever the source's was (CLP-D1 R16).
    let context = names.names.occurrences.iter().find(|o| o.base_table == t);
    let context = context.map(|o| o.id);
    // With the names the file has: what the editor compiles.
    let text_in = |ctx: Option<u32>, src: &str| -> Option<String> {
        let ctx = ctx.unwrap_or(0);
        let c = fmp12::calc::compile(&read(src)?, ctx, names).ok()?;
        fmp12::calc::decompile(&c.tokens, ctx, &names.names).ok()
    };
    let to_text = |src: &str| text_in(context, src);
    let summary = kid(b, "Summary");
    let mut s = match summary {
        Some(m) => {
            let own = |k: &str| names.field_named(context?, m.attr(k)?);
            let field = own("field").ok_or("unknown field")?;
            let by = match attr(Some(m), "by") {
                Some(_) => Some(own("by").ok_or("unknown field")?),
                None => None,
            };
            let op = named(&SUMMARIES, m.attr("operation").unwrap_or_default())
                .ok_or("unknown summary")?;
            let table = names.names.tables.iter().find(|x| x.id == t);
            let made = (table.and_then(|x| x.fields.get(&f))).ok_or("unknown field")?;
            FieldSpec {
                comment: made.comment.clone(),
                field_type: FieldType::Summary {
                    op,
                    field,
                    running: on(Some(m), "running"),
                    by,
                },
                repetitions_individually: on(Some(m), "individually"),
                ..FieldSpec::summary(&made.name, op, field)
            }
        }
        None => ed.field_spec(t, f).map_err(|e| e.to_string())?,
    };
    if on(b, "lost") {
        lost.push("options BaseCraft could not read".into());
    }
    if on(b, "external") {
        lost.push("external container storage".into());
    }
    if attr(b, "autoIndex").is_some() {
        s.storage.auto_index = false;
    }
    let mut kept = None;
    if let FieldType::Calculated {
        formula,
        stored,
        skip_empty,
        context: own,
    } = &mut s.field_type
    {
        let src = calc_of(Some(e)).unwrap_or_default();
        // Its own occurrence when it was given one: another would change what
        // the formula means.
        match text_in(own.or(context), &src) {
            Some(x) => *formula = x,
            None => kept = Some(src),
        }
        *stored = attr(b, "stored").is_none();
        *skip_empty = !on(b, "alwaysEvaluate");
    }
    if s.field_type == FieldType::Normal {
        let a = &mut s.auto_enter;
        if on(auto, "calculation") {
            let src = calc_of(auto).unwrap_or_default();
            match to_text(&src) {
                Some(x) => a.calculation = Some(x),
                None => kept = Some(src),
            }
        }
        if let Some(x) = kid(auto, "Serial") {
            a.serial = Some(x.attr("nextValue").unwrap_or("1").to_string());
            a.serial_on_commit = x.attr("generate") == Some("OnCommit");
            a.serial_increment = (x.attr("increment"))
                .and_then(|n| n.parse().ok())
                .filter(|n| (1..=32767).contains(n))
                .unwrap_or(1);
        }
        // `PreviousRecord` is read with the field (SCH-03 §2.11).
        let value = attr(b, "value")
            .or(attr(auto, "value"))
            .filter(|v| v != "PreviousRecord");
        if let Some(v) = value {
            a.stamp = named(&STAMPS, &v);
            if a.stamp.is_none() {
                lost.push(format!("auto-enter value {v}"));
            }
        }
        if on(auto, "furigana") {
            lost.push("furigana".into());
        }
        if let Some(l) = kid(auto, "Lookup") {
            let occurrence =
                |tag: &str, k: &str| names.occurrence_named(kid(Some(l), tag)?.attr(k)?);
            let from = occurrence("Field", "table");
            let field =
                from.and_then(|o| names.field_named(o, kid(Some(l), "Field")?.attr("name")?));
            let start = (occurrence("Table", "name"))
                .filter(|o| names.table_of(*o) == Some(t))
                .or(context);
            let no_match = kid(b, "NoMatch");
            let option = (kid(Some(l), "NoMatchCopyOption"))
                .or(no_match)
                .and_then(|n| n.attr("value"));
            let no_match = match option {
                Some("Lower") => NoMatch::Lower,
                Some("Higher") => NoMatch::Higher,
                Some("Constant") => {
                    NoMatch::Constant(no_match.map(Element::text).unwrap_or_default())
                }
                Some("DoNotCopy") | None => NoMatch::DontCopy,
                Some(o) => {
                    lost.push(format!("lookup option {o}"));
                    NoMatch::DontCopy
                }
            };
            let copy_empty = on(kid(Some(l), "CopyEmptyContent"), "value");
            match (start, from, field) {
                (Some(context), Some(from), Some(field)) => {
                    a.lookup = Some(Lookup {
                        context,
                        from,
                        field,
                        no_match,
                        copy_empty,
                    });
                }
                _ => lost.push("lookup: unknown field".into()),
            }
        } else if on(auto, "lookup") {
            lost.push("lookup".into());
        }
        let v = &mut s.validation;
        if attr(b, "strict").as_deref() == Some("TimeOfDay") {
            v.strict = Some(StrictType::TimeOfDay);
        } else if let Some(k) = kid(validation, "StrictDataType").map(Element::text)
            && !k.is_empty()
            && v.strict.is_none()
        {
            lost.push(format!("strict data type {k}"));
        }
        if let Some(from) = b.and_then(|b| b.attr("from")) {
            v.range = Some((from.into(), attr(b, "to").unwrap_or_default()));
        } else if kid(validation, "Range").is_some() {
            lost.push("validation range".into());
        }
        if let Some(name) = attr(b, "valueList").or(attr(validation, "valuelist")) {
            v.value_list = ed.value_list_id(&name);
            if v.value_list.is_none() {
                lost.push(format!("unknown value list {name}"));
            }
        }
        for (tag, k, flag) in [
            ("ValidationCalculation", &mut v.calculation, "calculation"),
            ("Message", &mut v.message, "message"),
        ] {
            let src = kid(b, tag).map(Element::text);
            *k = src.as_deref().and_then(to_text);
            if k.is_none()
                && (src.is_some()
                    || on(validation, flag)
                    || flag == "message" && on(validation, "messageCalc"))
            {
                lost.push(format!("validation {flag}"));
            }
        }
    }
    while let Err(e) = ed.set_field(t, f, &s) {
        // The lookup is what depends most on the other file.
        if s.auto_enter.lookup.take().is_none() {
            return Err(e.to_string());
        }
        lost.push(format!("lookup: {e}"));
    }
    if let Some(src) = kept {
        lost.push("formula kept as a comment".into());
        match comment_calc(&src) {
            Some(c) => ed.keep_formula(t, f, &c),
            None => lost.push("formula too long".into()),
        }
        return Ok(None);
    }
    Ok(matches!(s.field_type, FieldType::Calculated { .. }).then_some(s))
}
