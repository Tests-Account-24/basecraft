//! Installing a package (ADD-01 §2.5). `template.xml` has IO-07's grammar,
//! the clipboard IO-08's: fields and layout objects are written in the
//! second (`convert`) and go through [`Paster`]; steps are read by `steps`.
//!
//! Choices, each 🔸 or silent in the spec:
//! - a conflicting name of a base table, occurrence, layout or script gets
//!   « 2 », then « 3 »… (case ignored); the occurrence named like its base
//!   table (else its first one) becomes the table's own occurrence;
//! - formulas name the package's tables and fields as its source did
//!   (`SourceText`); the merge fields of texts by the names the file has
//!   (§2.4.1, T04);
//! - a script with full access privileges is installed without them;
//! - a step that loses a parameter is installed turned off; where it
//!   decides what runs (If, Loop…), its whole script is;
//! - a group's objects are installed without their group; tab and slide
//!   controls, popovers, web viewers and charts are not installed;
//! - whatever is left out is in [`Manifest::skipped`]. A failed install
//!   leaves the file unchanged.

use std::collections::BTreeMap;

use super::{AddonError, Files, read_strings, schema, xml_text};
use crate::clipboard::{CalcSite, Compiler, Pasted, PastedObject, Paster};
use crate::fields::{delete_field, read_fields};
use crate::layouts::{self, NewKind, NewObject, Part, Place, create_layout, set_layout_width};
use crate::occurrences::{OccDef, create_occurrence, rename_occurrence};
use crate::relations::{
    CREATE_1, CREATE_2, Criterion, DELETE_1, DELETE_2, Op, RelDef, create_relationship,
};
use crate::scripts::{self, FieldRef, ScriptDef, SortEntry, create_script, replace_steps};
use crate::tables::{self, Author, create_table};
use crate::update::Layout;
use crate::xmlimport::{Element, Node, parse};

/// What [`install`] added.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Manifest {
    /// The package's title.
    pub title: String,
    /// (id, name) of what was created.
    pub tables: Vec<(u32, String)>,
    pub occurrences: Vec<(u32, String)>,
    pub relationships: Vec<u32>,
    pub layouts: Vec<(u32, String)>,
    pub scripts: Vec<(u32, String)>,
    /// What the package had that was not installed, or not whole.
    pub skipped: Vec<String>,
}

pub(super) fn kids<'a>(e: &'a Element, name: &'a str) -> impl Iterator<Item = &'a Element> + 'a {
    e.all(name)
}

pub(super) fn kid<'a>(e: &'a Element, name: &str) -> Option<&'a Element> {
    elements(e).find(|c| c.name == name)
}

pub(super) fn elements(e: &Element) -> impl Iterator<Item = &Element> {
    e.children.iter().filter_map(|c| match c {
        Node::El(c) => Some(c),
        Node::Text(_) => None,
    })
}

/// The first descendant named `name`.
pub(super) fn find<'a>(e: &'a Element, name: &str) -> Option<&'a Element> {
    elements(e).find_map(|c| match c.name == name {
        true => Some(c),
        false => find(c, name),
    })
}

/// ADD-01 v1.1 §2.4.1: a text object's `<Text><Options>`, its 7.1 in
/// decimal (0 when absent). Found by `kind`, not the localised `type`.
pub fn text_options(o: &Element) -> u64 {
    kid(o, "Text")
        .and_then(|t| kid(t, "Options"))
        .and_then(|e| e.text().trim().parse().ok())
        .unwrap_or(0)
}

pub(super) fn num<T: std::str::FromStr>(e: &Element, attr: &str) -> Option<T> {
    e.attr(attr)?.trim().parse().ok()
}

/// A length of a layout: finite, and no longer than a layout can be.
fn length(e: &Element, attr: &str) -> Option<f64> {
    let v = num::<f64>(e, attr).filter(|v| v.is_finite())?;
    Some(v.clamp(0.0, 32_767.0))
}

pub(super) fn id_of(e: Option<&Element>) -> u32 {
    e.and_then(|e| num(e, "id")).unwrap_or(0)
}

/// The text of the formula in `e`'s `Calculation`.
pub(super) fn formula(e: &Element) -> Option<String> {
    Some(kid(kid(e, "Calculation")?, "Text")?.text())
}

/// `name`, or `name 2`, `name 3`… not in `taken` (case ignored); taken.
pub(crate) fn unique(name: &str, taken: &mut Vec<String>) -> String {
    let free = |n: &str| !taken.iter().any(|t| t.to_lowercase() == n.to_lowercase());
    let n = (1..)
        .map(|i| match i {
            1 => name.to_string(),
            _ => format!("{name} {i}"),
        })
        .find(|n| free(n))
        .unwrap_or_default();
    taken.push(n.clone());
    n
}

/// `None`: an operator not in IO-07's list.
fn op(name: &str) -> Option<Op> {
    Some(match name {
        "Equal" => Op::Eq,
        "NotEqual" => Op::Ne,
        "Less" => Op::Lt,
        "LessOrEqual" => Op::Le,
        "Greater" => Op::Gt,
        "GreaterOrEqual" => Op::Ge,
        "CartesianProduct" => Op::All,
        _ => return None,
    })
}

/// Template ids → target ids.
#[derive(Default)]
pub(super) struct Map {
    tables: BTreeMap<u32, u32>,
    /// Template occurrence → (target occurrence, template table).
    pub(super) occs: BTreeMap<u32, (u32, u32)>,
    /// (template table, template field) → target field.
    fields: BTreeMap<(u32, u32), u32>,
    pub(super) layouts: BTreeMap<u32, u32>,
    pub(super) scripts: BTreeMap<u32, u32>,
}

impl Map {
    /// A `FieldReference` (with its `TableOccurrenceReference`).
    pub(super) fn field(&self, e: &Element) -> Option<FieldRef> {
        let (occ, table) = *self.occs.get(&id_of(kid(e, "TableOccurrenceReference")))?;
        let field = *self.fields.get(&(table, id_of(Some(e))))?;
        Some(FieldRef {
            occurrence: occ,
            field,
        })
    }
}

pub(super) struct Installer<'a> {
    pub(super) p: Paster<'a>,
    /// String ID → its text in the package's source, and the one to use.
    pub(super) strings: BTreeMap<String, (String, String)>,
    pub(super) map: Map,
    pub(super) man: Manifest,
}

type Done = Result<(), AddonError>;

impl Installer<'_> {
    /// A name attribute, its string ID resolved (`TargetText`).
    pub(super) fn name(&self, e: &Element, attr: &str) -> String {
        let v = e.attr(attr).unwrap_or_default();
        self.strings.get(v).map_or(v, |s| &s.1).to_string()
    }

    /// The same as formulas have it (`SourceText`).
    fn source(&self, e: &Element, attr: &str) -> String {
        let v = e.attr(attr).unwrap_or_default();
        self.strings.get(v).map_or(v, |s| &s.0).to_string()
    }

    pub(super) fn skip(&mut self, what: String) {
        self.p.out.skipped.push(what);
    }

    /// Runs `f`; what it leaves out is said to be of `place`.
    fn within<T>(&mut self, place: &str, f: impl FnOnce(&mut Self) -> T) -> T {
        let from = self.p.out.skipped.len();
        let r = f(self);
        for s in &mut self.p.out.skipped[from..] {
            *s = format!("{place}: {s}");
        }
        r
    }

    fn taken(&self, cat: &[u8; 2]) -> Result<Vec<String>, AddonError> {
        let all = tables::read_catalog(self.p.file, cat).map_err(schema)?;
        Ok(all.entries.into_values().map(|e| e.name).collect())
    }

    fn tables(&mut self, s: &Element) -> Done {
        let mut taken = self.taken(&tables::TABLES)?;
        let mut occ_taken = self.taken(&tables::OCCURRENCES)?;
        let (who, storage) = (self.p.who, self.p.storage);
        // Plan every occurrence name before anything is created.
        let mut planned: Vec<(u32, u32, &Element, String)> = vec![];
        let occs = kid(s, "TableOccurrenceCatalog");
        for o in occs.into_iter().flat_map(|c| kids(c, "TableOccurrence")) {
            let name = self.name(o, "name");
            // IO-07: its table number is the other file's, not the
            // number of a table of the package.
            if o.attr("type") == Some("External") {
                self.skip(format!("occurrence {name}: table of another file"));
                continue;
            }
            let table = id_of(find(o, "BaseTableReference"));
            let new = unique(&name, &mut occ_taken);
            planned.push((id_of(Some(o)), table, o, new));
        }
        let mut made = vec![];
        let cat = kid(s, "BaseTableCatalog");
        for t in cat.into_iter().flat_map(|c| kids(c, "BaseTable")) {
            let tid = id_of(Some(t));
            let readable = self.name(t, "name");
            let name = unique(&readable, &mut taken);
            let c = create_table(self.p.file, &name, who, storage).map_err(schema)?;
            // The package's fields replace the default ones.
            let defaults = read_fields(self.p.file, c.id).map_err(schema)?;
            for id in defaults.fields.keys() {
                delete_field(self.p.file, c.id, *id, who, storage).map_err(schema)?;
            }
            self.map.tables.insert(tid, c.id);
            // The table's own occurrence: the one named like it, else its first.
            let own = planned
                .iter()
                .find(|p| p.1 == tid && self.name(p.2, "name") == readable)
                .or_else(|| planned.iter().find(|p| p.1 == tid));
            let mut shown = name.clone();
            if let Some((oid, _, o, new)) = own {
                rename_occurrence(self.p.file, c.occurrence, new, who, storage).map_err(schema)?;
                self.map.occs.insert(*oid, (c.occurrence, tid));
                let source = self.source(o, "name");
                let renamed = &mut self.p.out.renamed.occurrences;
                renamed.insert(c.occurrence, source);
                shown.clone_from(new);
            }
            self.man.tables.push((c.id, name));
            self.man.occurrences.push((c.occurrence, shown));
            made.push((t, tid, c.id, c.occurrence));
        }
        for (oid, table, o, new) in planned {
            if self.map.occs.contains_key(&oid) {
                continue;
            }
            let Some(&t) = self.map.tables.get(&table) else {
                self.skip(format!("occurrence {new}: no base table"));
                continue;
            };
            let id = create_occurrence(self.p.file, &new, &OccDef::new(0, t), who, storage)
                .map_err(schema)?;
            self.map.occs.insert(oid, (id, table));
            let source = self.source(o, "name");
            self.p.out.renamed.occurrences.insert(id, source);
            self.man.occurrences.push((id, new));
        }
        self.p.version += 1;
        for (t, tid, id, occ) in made {
            self.fields(t, tid, id, occ)?;
        }
        Ok(())
    }

    fn fields(&mut self, t: &Element, tid: u32, table: u32, occ: u32) -> Done {
        let list = find(t, "FieldCatalog").and_then(|c| kid(c, "ObjectList"));
        for f in list.into_iter().flat_map(|l| kids(l, "Field")) {
            let clip = self.clip_field(f);
            // « Evaluer ce calcul à partir du contexte ».
            let from = id_of(find(f, "TableOccurrenceReference"));
            let from = self.map.occs.get(&from).filter(|o| o.1 == tid);
            let occ = from.map_or(occ, |o| o.0);
            let had = self.p.out.fields.len();
            self.p.field(&clip, table, occ).map_err(schema)?;
            let Some(made) = self.p.out.fields.get(had).map(|p| p.id) else {
                continue;
            };
            self.map.fields.insert((tid, id_of(Some(f))), made);
            let source = self.source(f, "name");
            self.p.out.renamed.fields.insert((table, made), source);
        }
        Ok(())
    }

    /// The two occurrences of relationship `r`, by their names in the
    /// package.
    fn sides(&self, r: &Element) -> String {
        ["LeftTable", "RightTable"]
            .map(|side| {
                let o = kid(r, side).and_then(|e| kid(e, "TableOccurrenceReference"));
                o.map(|o| self.name(o, "name")).unwrap_or_default()
            })
            .join(" - ")
    }

    fn relationships(&mut self, s: &Element) -> Done {
        let list = kid(s, "RelationshipCatalog");
        for r in list.into_iter().flat_map(|c| kids(c, "Relationship")) {
            let side = |tag: &str| -> Option<(u32, u32, bool, bool)> {
                let e = kid(r, tag)?;
                let o = id_of(kid(e, "TableOccurrenceReference"));
                let (occ, table) = *self.map.occs.get(&o)?;
                let on = |a: &str| e.attr(a) == Some("True");
                Some((occ, table, on("cascadeCreate"), on("cascadeDelete")))
            };
            let (Some(l), Some(rt)) = (side("LeftTable"), side("RightTable")) else {
                let sides = self.sides(r);
                self.skip(format!("relationship {sides}: unknown occurrence"));
                continue;
            };
            // With fewer criteria it would relate, and delete, more records
            // than the package's: all of them, or no relationship.
            let preds = kid(r, "JoinPredicateList");
            let criteria: Option<Vec<Criterion>> = preds
                .into_iter()
                .flat_map(|l| kids(l, "JoinPredicate"))
                .map(|p| {
                    let f = |tag: &str, table: u32| {
                        let fr = kid(p, tag).and_then(|e| kid(e, "FieldReference"));
                        self.map.fields.get(&(table, id_of(fr))).copied()
                    };
                    Some(Criterion {
                        op: op(p.attr("type").unwrap_or_default())?,
                        field1: f("LeftField", l.1)?,
                        field2: f("RightField", rt.1)?,
                    })
                })
                .collect();
            let Some(criteria) = criteria.filter(|c| !c.is_empty()) else {
                let sides = self.sides(r);
                self.skip(format!(
                    "relationship {sides}: a criterion that cannot be installed"
                ));
                continue;
            };
            let mut def = RelDef::new(l.0, rt.0, criteria);
            for (on, bit) in [
                (l.2, CREATE_1),
                (l.3, DELETE_1),
                (rt.2, CREATE_2),
                (rt.3, DELETE_2),
            ] {
                if on {
                    def.flags |= bit;
                }
            }
            let id = create_relationship(self.p.file, &def, self.p.who, self.p.storage)
                .map_err(schema)?;
            self.man.relationships.push(id);
        }
        Ok(())
    }

    fn layouts(&mut self, s: &Element) -> Done {
        let (who, storage) = (self.p.who, self.p.storage);
        let mut taken: Vec<String> = layouts::read_layouts(self.p.file)
            .map_err(schema)?
            .into_values()
            .map(|l| l.name)
            .collect();
        let list = kid(s, "LayoutCatalog");
        for l in list.into_iter().flat_map(|c| kids(c, "Layout")) {
            let given = self.name(l, "name");
            let occ = id_of(kid(l, "TableOccurrenceReference"));
            let Some(&(occ, _)) = self.map.occs.get(&occ) else {
                self.skip(format!("layout {given}: unknown occurrence"));
                continue;
            };
            let name = unique(&given, &mut taken);
            let hidden = kid(l, "Options").and_then(|o| o.attr("hidden")) == Some("True");
            let form = NewKind::Form;
            let id = create_layout(self.p.file, &name, occ, form, !hidden, None, who, storage)
                .map_err(schema)?;
            self.map.layouts.insert(id_of(Some(l)), id);
            self.man.layouts.push((id, name.clone()));
            if let Some(w) = length(l, "width").filter(|w| *w >= 1.0) {
                set_layout_width(self.p.file, id, w, who, storage).map_err(schema)?;
            }
            self.within(&format!("layout {name}"), |i| i.parts(l, id))?;
        }
        Ok(())
    }

    fn parts(&mut self, l: &Element, id: u32) -> Done {
        use layouts::{
            PART_BOTTOM_NAVIGATION, PART_SUB_SUMMARY_ABOVE, PART_SUB_SUMMARY_BELOW,
            PART_TITLE_FOOTER, PART_TOP_NAVIGATION,
        };
        let mut parts: Vec<&Element> = vec![];
        let mut defs: Vec<Part> = vec![];
        let list = kid(l, "PartsList");
        for p in list.into_iter().flat_map(|p| kids(p, "Part")) {
            let def = kid(p, "Definition").and_then(|d| {
                let kind: u64 = num(d, "kind")?;
                let known = kind <= PART_TITLE_FOOTER
                    || [PART_TOP_NAVIGATION, PART_BOTTOM_NAVIGATION].contains(&kind);
                let part = Part::new(kind, length(d, "absolute")?, length(d, "size")?);
                known.then(|| (kind, part.with_options(num(d, "Options").unwrap_or(0))))
            });
            let Some((kind, def)) = def else {
                let what = p.attr("type").unwrap_or_default();
                self.skip(format!("part {what} and its objects"));
                continue;
            };
            if [PART_SUB_SUMMARY_ABOVE, PART_SUB_SUMMARY_BELOW].contains(&kind) {
                self.skip("sub-summary part: the field it is sorted by".into());
            }
            parts.push(p);
            defs.push(def);
        }
        if !defs.is_empty() {
            layouts::set_parts(self.p.file, id, &defs, self.p.who, self.p.storage)
                .map_err(schema)?;
        }
        let mut pasted = vec![];
        for (n, p) in (1u32..).zip(&parts) {
            let objs = kid(p, "ObjectList");
            for o in objs.into_iter().flat_map(|l| kids(l, "LayoutObject")) {
                self.object(id, o, Place::Part(n), (0.0, 0.0), 0, &mut pasted)?;
            }
        }
        self.p.labels(id, &pasted).map_err(schema)
    }

    /// Adds `o`, and what it holds, to `layout`, moved by `by` (left, top).
    fn object(
        &mut self,
        layout: u32,
        o: &Element,
        place: Place,
        by: (f64, f64),
        depth: u8,
        pasted: &mut Vec<PastedObject>,
    ) -> Done {
        if depth > 8 {
            self.skip("objects nested too deep".into());
            return Ok(());
        }
        let kind: u64 = num(o, "kind").unwrap_or(0);
        let ty = o.attr("type").unwrap_or_default();
        let list = kid(o, "ObjectList").or_else(|| kid(kid(o, "Portal")?, "ObjectList"));
        let held: Vec<&Element> = list
            .into_iter()
            .flat_map(|l| kids(l, "LayoutObject"))
            .collect();
        let clip = self.clip_object(o, kind, by);
        match kind {
            layouts::OBJ_TEXT
            | layouts::OBJ_LINE
            | layouts::OBJ_RECTANGLE
            | layouts::OBJ_BUTTON
            | layouts::OBJ_FIELD => {
                let made = self.p.object(layout, &clip, place, false, pasted);
                made.map_err(schema)?;
            }
            // LAY-14 §2.3: its members' bounds are relative to it.
            layouts::OBJ_GROUP => {
                self.skip("group: its objects are installed without it".into());
                let b = crate::clipboard::bounds(&clip);
                for c in held {
                    self.object(layout, c, place, (b.left, b.top), depth + 1, pasted)?;
                }
            }
            layouts::OBJ_PORTAL => {
                let Some(obj) = self.portal(o, &clip) else {
                    let n = held.len();
                    self.skip(format!("portal and its {n} objects: unknown occurrence"));
                    return Ok(());
                };
                let made = self.p.add(layout, &clip, place, kind, obj, pasted);
                let inside = Place::Portal(made.map_err(schema)?);
                for c in held {
                    self.object(layout, c, inside, (0.0, 0.0), depth + 1, pasted)?;
                }
            }
            k => {
                let held = match held.len() {
                    0 => String::new(),
                    n => format!(" and its {n} objects"),
                };
                self.skip(format!("object {ty} ({k}){held}"));
            }
        }
        Ok(())
    }

    /// A portal, without the objects in it.
    fn portal(&mut self, o: &Element, clip: &Element) -> Option<NewObject> {
        let p = kid(o, "Portal")?;
        let occ = id_of(kid(p, "TableOccurrenceReference"));
        let (occ, _) = *self.map.occs.get(&occ)?;
        let options = kid(p, "Options");
        let first = options.and_then(|e| num::<u64>(e, "index")).unwrap_or(1);
        let rows = options.and_then(|e| length(e, "show")).unwrap_or(1.0);
        let flags = options.and_then(|e| e.text().trim().parse().ok());
        let b = crate::clipboard::bounds(clip);
        let first = first.clamp(1, u64::from(u32::MAX));
        let record = layouts::portal_record(b, occ, first, rows, flags.unwrap_or(0));
        let mut obj: NewObject = record.into();
        if let Some(s) = kid(p, "SortSpecification") {
            let (sort, whole) = self.sort(s);
            if !whole {
                self.skip("portal: part of its sort order".into());
            }
            obj.sort = Some(sort).filter(|s| !s.is_empty());
        }
        if let Some(c) = formula(p) {
            obj.uses = self.fields_in(&c);
            obj.filter = self.p.compile(&c, CalcSite::Step, "portal filter");
        }
        Some(obj)
    }

    /// The package's fields named `Occurrence::Field` in formula `text`.
    fn fields_in(&self, text: &str) -> Vec<FieldRef> {
        let names = &self.p.out.renamed;
        let mut out = vec![];
        for &(occurrence, tid) in self.map.occs.values() {
            let Some(o) = names.occurrences.get(&occurrence) else {
                continue;
            };
            let table = self.map.tables.get(&tid).copied().unwrap_or(0);
            for ((_, field), f) in names.fields.iter().filter(|f| f.0.0 == table) {
                let used = text.match_indices(&format!("{o}::{f}")).any(|(at, m)| {
                    let next = text[at + m.len()..].chars().next();
                    !next.is_some_and(char::is_alphanumeric)
                });
                if used {
                    let field = *field;
                    out.push(FieldRef { occurrence, field });
                }
            }
        }
        out
    }

    /// The keys of a `SortSpecification`, and whether they are whole.
    pub(super) fn sort(&self, s: &Element) -> (Vec<SortEntry>, bool) {
        let mut whole = true;
        let mut out = vec![];
        let of = |k: &Element, tag: &str| -> Option<FieldRef> {
            self.map.field(kid(kid(k, tag)?, "FieldReference")?)
        };
        for k in kid(s, "SortList").into_iter().flat_map(|l| kids(l, "Sort")) {
            let down = match k.attr("type") {
                Some("Ascending") => Some(false),
                Some("Descending") => Some(true),
                _ => None,
            };
            let (Some(f), Some(down)) = (of(k, "PrimaryField"), down) else {
                whole = false;
                continue;
            };
            let mut key = SortEntry::new(f.occurrence, f.field, down);
            if kid(k, "SummaryField").is_some() {
                let f = of(k, "SummaryField");
                whole &= f.is_some();
                key.summary = f.map(|f| (f.occurrence, f.field));
            }
            key.language = id_of(kid(k, "LanguageReference"));
            out.push(key);
        }
        (out, whole)
    }

    /// The package's scripts, empty: what follows can name any of them.
    fn scripts(&mut self, s: &Element) -> Result<Vec<(u32, String)>, AddonError> {
        let mut taken: Vec<String> = scripts::read_scripts(self.p.file)
            .map_err(schema)?
            .into_values()
            .map(|s| s.name)
            .collect();
        let mut made = vec![];
        for sc in script_list(s) {
            let name = unique(&self.name(sc, "name"), &mut taken);
            let o = kid(sc, "Options");
            let on = |k: &str| o.and_then(|o| o.attr(k)) == Some("True");
            // It would run with more rights than the user's account.
            if on("runwithfullaccess") {
                self.skip(format!("script {name}: its full access privileges"));
            }
            let def = ScriptDef {
                name: name.clone(),
                in_menu: !on("hidden"),
                full_access: false,
                steps: vec![],
            };
            let id = create_script(self.p.file, &def, None, self.p.who, self.p.storage)
                .map_err(schema)?;
            self.map.scripts.insert(id_of(Some(sc)), id);
            self.man.scripts.push((id, name.clone()));
            made.push((id, name));
        }
        Ok(made)
    }

    fn steps(&mut self, s: &Element, made: &[(u32, String)]) -> Done {
        for (sc, (id, name)) in script_list(s).into_iter().zip(made) {
            let all = kid(sc, "ObjectList");
            let all: Vec<&Element> = all.into_iter().flat_map(|l| kids(l, "Step")).collect();
            let mut steps = self.within(&format!("script {name}"), |i| i.read_steps(&all));
            if !steps.is_empty() {
                scripts::link_branches(&mut steps);
                replace_steps(self.p.file, *id, &steps, self.p.who, self.p.storage)
                    .map_err(schema)?;
            }
        }
        Ok(())
    }
}

fn script_list(s: &Element) -> Vec<&Element> {
    let c = kid(s, "ScriptCatalog");
    c.into_iter().flat_map(|c| kids(c, "Script")).collect()
}

/// The string table of `files` for `lang` (else English, R6): string ID →
/// (`SourceText`, `TargetText`).
pub(super) fn strings(
    files: &Files,
    lang: &str,
) -> Result<BTreeMap<String, (String, String)>, AddonError> {
    let table = files
        .get(&format!("{lang}.xml"))
        .or_else(|| files.get("en.xml"));
    let all = table.map(|b| read_strings(b)).transpose()?;
    let all = all.unwrap_or_default().into_iter();
    Ok(all.map(|e| (e.id, (e.source, e.target))).collect())
}

/// Installs the package `files` into `file` (§2.5): the string table
/// `<lang>.xml` (else `en.xml`) resolves the names; `compile` takes the
/// formulas, with the names the package's source has. Records are not
/// imported. The second value has the fields made, whose options this crate
/// does not all write. On failure `file` is unchanged.
pub fn install(
    file: &mut Vec<u8>,
    files: &Files,
    lang: &str,
    compile: Option<Compiler<'_>>,
    who: Author<'_>,
    storage: Layout,
) -> Result<(Manifest, Pasted), AddonError> {
    let template = files
        .get("template.xml")
        .and_then(|t| xml_text(t))
        .ok_or(AddonError::Package("template.xml"))?;
    let root = parse(&template).map_err(|_| AddonError::Package("template.xml"))?;
    let structure = kid(&root, "Structure")
        .and_then(|s| kid(s, "AddAction"))
        .ok_or(AddonError::Package("template.xml"))?;
    let strings = strings(files, lang)?;
    let title = root
        .attr("File")
        .unwrap_or_default()
        .trim_end_matches(".fmp12")
        .to_string();
    // Nothing can be added beside one: say why, in words.
    if !script_list(structure).is_empty() && scripts::any_full_access(file).map_err(schema)? {
        return Err(AddonError::Schema(scripts::FULL_ACCESS_REFUSED.into()));
    }
    let original = file.clone();
    let mut ins = Installer {
        p: Paster::new(file, compile, who, storage),
        strings,
        map: Map::default(),
        man: Manifest {
            title,
            ..Manifest::default()
        },
    };
    // Catalogues that are not installed.
    let known = [
        "BaseDirectoryCatalog",
        "BaseTableCatalog",
        "TableOccurrenceCatalog",
        "RelationshipCatalog",
        "ScriptCatalog",
        "ThemeCatalog",
        "LayoutCatalog",
    ];
    for c in elements(structure).filter(|c| !known.contains(&&*c.name)) {
        let n = elements(c).filter(|e| e.attr("id").is_some()).count();
        if n > 0 {
            ins.skip(format!("{}: {n}", c.name));
        }
    }
    let done = ins.tables(structure).and_then(|()| {
        ins.relationships(structure)?;
        let made = ins.scripts(structure)?;
        ins.layouts(structure)?;
        ins.steps(structure, &made)
    });
    let (mut man, out) = (ins.man, ins.p.out);
    if let Err(e) = done {
        *file = original;
        return Err(e);
    }
    man.skipped.clone_from(&out.skipped);
    Ok((man, out))
}
