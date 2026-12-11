//! CAL-20 v1.0: the Design functions, over a [`Design`] hook.
//!
//! General rules (§2.1): `""` or the file's own name is the current file,
//! any other file gives empty; an unknown table, layout, field or value
//! list gives empty with error 0; lists are one item per line with no final
//! return; names are matched without case. `GetNextSerialValue` stays with
//! [`crate::Context::next_serial_value`].
//!
//! Choices (🔸): `FieldNames` / `FieldIDs` look for a layout first, then an
//! occurrence (its base table's fields in hook order); `LayoutObjectNames`
//! lists in the hook's object order (the observed list follows the
//! stacking order, back to front), with `<` `>` around a portal's or
//! group's content when it is named or holds a named object. LAY-02 v1.4
//! §2.9: any other container (tab or slide panel, popover button,
//! popover, button bar) gets `<` `>` only when named, even when empty;
//! unnamed (a tab or slide control), its content is listed in its place;
//! `FieldAnnotation` and `FieldDisplayNames` are always empty; `RelationInfo`
//! `Options:` is always empty.

/// A base table (SCH-01).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BaseTable {
    pub id: u32,
    pub name: String,
    pub comment: String,
}

/// A table occurrence (SCH-04): `table` is its base table's id; `file` the
/// name of its data source's file, empty for this file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Occurrence {
    pub id: u32,
    pub name: String,
    pub table: u32,
    pub file: String,
}

/// A field (SCH-02): `kind` is `Standard`, `StoredCalc`, `UnstoredCalc`,
/// `Summary` or `Global`; `data_type` `Text`, `Number`, `Date`, `Time`,
/// `Timestamp` or `Container`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Field {
    pub id: u32,
    pub name: String,
    pub kind: String,
    pub data_type: String,
    pub indexed: bool,
    pub repetitions: u32,
    pub comment: String,
}

/// A layout (LAY-01) and its occurrence.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Layout {
    pub id: u32,
    pub name: String,
    pub occurrence: u32,
}

/// A layout object (LAY-02) in object order, a portal's or group's
/// objects in `children`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LayoutObject {
    /// Empty when unnamed.
    pub name: String,
    /// A field object's (occurrence, field).
    pub field: Option<(u32, u32)>,
    /// A portal or a group.
    pub container: bool,
    pub children: Vec<LayoutObject>,
    /// Left, top, right, bottom, in points from the layout's corner.
    pub bounds: [i64; 4],
    pub rotation: i64,
    /// Repetitions shown and whether vertically.
    pub repetitions: u32,
    pub vertical: bool,
    /// The control style (`Standard`, …).
    pub style: String,
    /// CAL-21 `objectType` (`text`, `button`, …); empty: `field` for a
    /// field object, `portal` for a container.
    pub kind: String,
    /// LAY-03: the data format; `None` shows the value's own text.
    pub format: Option<crate::display::FieldFormat>,
    /// LAY-05: « Masquer objet quand », evaluated on the current record
    /// for `isObjectHidden`.
    pub hide: Option<crate::Expr>,
    /// LAY-09: a text object's (or button's) stored text, merged by
    /// [`Design::merge_text`] for `content`.
    pub text: Option<String>,
    /// LAY-09 v1.5 §2.5: a text object without the placeholder bit, whose
    /// `content` is its text as stored.
    pub literal: bool,
    /// LAY-06: the bounds in the current window (anchors applied), in
    /// layout coordinates; `None` uses [`LayoutObject::bounds`].
    pub shown: Option<[i64; 4]>,
    /// LAY-02 v1.4 §2.9: the front panel of its tab or slide control
    /// (`isFrontTabPanel`, `isFrontPanel`).
    pub front: bool,
}

/// A relationship (SCH-04): predicates `(left field, operator, right
/// field)` between occurrences `left` and `right`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Relationship {
    pub left: u32,
    pub right: u32,
    pub predicates: Vec<(u32, String, u32)>,
}

/// What the Design functions read of a file (CAL-20 §4).
pub trait Design {
    /// The current file's name, without extension.
    fn file_name(&self) -> String;
    /// `DatabaseNames`: the open files.
    fn database_names(&self) -> Vec<String>;
    /// `WindowNames`: front first.
    fn window_names(&self) -> Vec<String>;
    /// SCH-05 v1.4: every open file's windows as `(file, window)`, in
    /// stacking order, front first. Default: the current file's only.
    fn all_windows(&self) -> Vec<(String, String)> {
        let f = self.file_name();
        self.window_names()
            .into_iter()
            .map(|w| (f.clone(), w))
            .collect()
    }
    /// The occurrence of unqualified field names (the current layout's).
    fn context_occurrence(&self) -> Option<u32>;
    /// Base tables in creation order.
    fn tables(&self) -> Vec<BaseTable>;
    fn occurrences(&self) -> Vec<Occurrence>;
    /// A base table's fields in creation order.
    fn fields(&self, table: u32) -> Vec<Field>;
    /// Layouts in layout order (no folder or separator).
    fn layouts(&self) -> Vec<Layout>;
    fn layout_objects(&self, layout: u32) -> Vec<LayoutObject>;
    /// Scripts `(id, name)` in script order (no folder or separator).
    fn scripts(&self) -> Vec<(u32, String)>;
    /// Value lists `(id, name)`.
    fn value_lists(&self) -> Vec<(u32, String)>;
    /// A value list's items (SCH-06).
    fn value_list_items(&self, id: u32) -> Vec<String>;
    fn relationships(&self) -> Vec<Relationship>;
    /// LAY-09: a text object's stored text as browse mode shows it
    /// (merge fields, variables and symbols replaced).
    fn merge_text(&self, stored: &str) -> String {
        stored.to_string()
    }
    /// CAL-21: the current window's layout, for `GetLayoutObjectAttribute`.
    fn current_layout(&self) -> Option<u32> {
        None
    }
    /// LAY-03: the stored text of `field` (of `occurrence`) on the
    /// current record, for « Tel que saisi »; `None` uses the value's text.
    fn field_text(&self, _occurrence: u32, _field: u32) -> Option<String> {
        None
    }
    /// CAL-41b §2.5: the `ModCount` of base table `table` (`field`
    /// `None`) or of one of its fields (🔸 what it counts; 0 when unknown).
    fn mod_count(&self, _table: u32, _field: Option<u32>) -> u32 {
        0
    }
    /// CAL-41b §2.7: a value list's `Source` in `FileMaker_ValueLists`:
    /// `Custom`, `Field`, `External` or `Related` (empty when unknown).
    fn value_list_source(&self, _id: u32) -> String {
        String::new()
    }
}

/// The Design functions evaluated here (`GetNextSerialValue` aside).
pub const FUNCTIONS: &[(&str, usize)] = &[
    ("BaseTableComment", 2),
    ("BaseTableIDs", 1),
    ("BaseTableNames", 1),
    ("DatabaseNames", 0),
    ("FieldAnnotation", 2),
    ("FieldBounds", 3),
    ("FieldComment", 2),
    ("FieldDisplayNames", 2),
    ("FieldIDs", 2),
    ("FieldNames", 2),
    ("FieldRepetitions", 3),
    ("FieldStyle", 3),
    ("FieldType", 2),
    ("LayoutIDs", 1),
    ("LayoutNames", 1),
    ("LayoutObjectNames", 2),
    ("RelationInfo", 2),
    ("ScriptIDs", 1),
    ("ScriptNames", 1),
    ("TableIDs", 1),
    ("TableNames", 1),
    ("ValueListIDs", 1),
    ("ValueListItems", 2),
    ("ValueListNames", 1),
    ("WindowNames", 1),
];

pub(crate) fn is_design(f: &str) -> bool {
    FUNCTIONS.iter().any(|(n, _)| *n == f)
}

fn same(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

fn lines<T: ToString>(it: impl IntoIterator<Item = T>) -> String {
    it.into_iter()
        .map(|x| x.to_string())
        .collect::<Vec<_>>()
        .join("\r")
}

/// Function `f` on its arguments as text; empty without a design or for
/// another file.
pub fn call(f: &str, args: &[String], d: Option<&dyn Design>) -> String {
    let Some(d) = d else {
        return String::new();
    };
    let file = args.first().map_or("", String::as_str);
    let current = file.is_empty() || same(file, &d.file_name());
    match f {
        "DatabaseNames" => return lines(d.database_names()),
        // SCH-05 v1.2 (X11), v1.4 (X13): no argument lists every file's
        // windows, `""` the current file's, a name that file's, front first.
        "WindowNames" if args.is_empty() => {
            return lines(d.all_windows().into_iter().map(|(_, w)| w));
        }
        "WindowNames" if current => return lines(d.window_names()),
        "WindowNames" => {
            return lines(
                d.all_windows()
                    .into_iter()
                    .filter(|(f, _)| same(f, file))
                    .map(|(_, w)| w),
            );
        }
        _ if !current => return String::new(),
        _ => {}
    }
    let arg = |i: usize| args.get(i).map_or("", String::as_str);
    let occs = d.occurrences();
    let occ_named = |n: &str| occs.iter().find(|o| same(&o.name, n));
    match f {
        "BaseTableNames" => lines(d.tables().into_iter().map(|t| t.name)),
        "BaseTableIDs" => lines(d.tables().into_iter().map(|t| t.id)),
        "BaseTableComment" => d
            .tables()
            .into_iter()
            .find(|t| same(&t.name, arg(1)))
            .map(|t| t.comment)
            .unwrap_or_default(),
        "TableNames" | "TableIDs" => {
            let mut o: Vec<&Occurrence> = occs.iter().collect();
            o.sort_by(|a, b| {
                (a.name.to_lowercase(), &a.name).cmp(&(b.name.to_lowercase(), &b.name))
            });
            if f == "TableNames" {
                lines(o.iter().map(|o| &o.name))
            } else {
                lines(o.iter().map(|o| o.id))
            }
        }
        "LayoutNames" => lines(d.layouts().into_iter().map(|l| l.name)),
        "LayoutIDs" => lines(d.layouts().into_iter().map(|l| l.id)),
        "ScriptNames" => lines(d.scripts().into_iter().map(|s| s.1)),
        "ScriptIDs" => lines(d.scripts().into_iter().map(|s| s.0)),
        "ValueListNames" | "ValueListIDs" => {
            let mut v = d.value_lists();
            v.sort_by_key(|x| x.0);
            if f == "ValueListNames" {
                lines(v.into_iter().map(|x| x.1))
            } else {
                lines(v.into_iter().map(|x| x.0))
            }
        }
        "ValueListItems" => d
            .value_lists()
            .into_iter()
            .find(|x| same(&x.1, arg(1)))
            .map(|x| lines(d.value_list_items(x.0)))
            .unwrap_or_default(),
        "FieldNames" | "FieldIDs" => {
            let ids = f == "FieldIDs";
            if let Some(l) = d.layouts().into_iter().find(|l| same(&l.name, arg(1))) {
                let mut out = vec![];
                walk(&d.layout_objects(l.id), &mut |o| {
                    let Some((oc, fd)) = o.field else { return };
                    out.push(match (ids, oc == l.occurrence) {
                        (true, true) => fd.to_string(),
                        (true, false) => format!("{oc}::{fd}"),
                        (false, local) => {
                            let field = field_of(d, &occs, oc, fd).map(|f| f.name);
                            let name = field.unwrap_or_default();
                            match occs.iter().find(|x| x.id == oc) {
                                Some(x) if !local => format!("{}::{name}", x.name),
                                _ => name,
                            }
                        }
                    });
                });
                return lines(out);
            }
            match occ_named(arg(1)) {
                Some(o) => {
                    let fs = d.fields(o.table);
                    if ids {
                        lines(fs.into_iter().map(|f| f.id))
                    } else {
                        lines(fs.into_iter().map(|f| f.name))
                    }
                }
                None => String::new(),
            }
        }
        "FieldType" | "FieldComment" | "FieldAnnotation" | "FieldDisplayNames" => {
            let Some((_, fd)) = resolve(d, &occs, arg(1)) else {
                return String::new();
            };
            match f {
                "FieldType" => format!(
                    "{} {} {} {}",
                    fd.kind,
                    fd.data_type,
                    if fd.indexed { "Indexed" } else { "Unindexed" },
                    fd.repetitions
                ),
                "FieldComment" => fd.comment,
                _ => String::new(),
            }
        }
        "FieldBounds" | "FieldRepetitions" | "FieldStyle" => {
            let Some(l) = d.layouts().into_iter().find(|l| same(&l.name, arg(1))) else {
                return String::new();
            };
            let Some((oc, fd)) = resolve_on(d, &occs, arg(2), Some(l.occurrence)) else {
                return String::new();
            };
            let mut first = None;
            walk(&d.layout_objects(l.id), &mut |o| {
                if first.is_none() && o.field == Some((oc, fd.id)) {
                    first = Some(o.clone());
                }
            });
            let Some(o) = first else {
                return String::new();
            };
            match f {
                "FieldBounds" => {
                    let [l, t, r, b] = o.bounds;
                    format!("{l} {t} {r} {b} {}", o.rotation)
                }
                "FieldRepetitions" => format!(
                    "{} {}",
                    o.repetitions,
                    if o.vertical { "vertical" } else { "horizontal" }
                ),
                _ => o.style,
            }
        }
        "LayoutObjectNames" => {
            let Some(l) = d.layouts().into_iter().find(|l| same(&l.name, arg(1))) else {
                return String::new();
            };
            let mut out = vec![];
            names(&d.layout_objects(l.id), &mut out);
            lines(out)
        }
        "RelationInfo" => {
            let Some(me) = occ_named(arg(1)) else {
                return String::new();
            };
            let fname =
                |o: u32, f: u32| field_of(d, &occs, o, f).map_or_else(String::new, |x| x.name);
            let oname = |o: u32| occs.iter().find(|x| x.id == o).map(|x| x.name.clone());
            let mut blocks = vec![];
            for r in d.relationships() {
                let (other, mine_left) = if r.left == me.id {
                    (r.right, true)
                } else if r.right == me.id {
                    (r.left, false)
                } else {
                    continue;
                };
                let Some(other_occ) = occs.iter().find(|x| x.id == other) else {
                    continue;
                };
                let source = if other_occ.file.is_empty() {
                    d.file_name()
                } else {
                    other_occ.file.clone()
                };
                let mut b = vec![
                    format!("Source:{source}"),
                    format!("Table:{}", other_occ.name),
                    "Options:".into(),
                ];
                for (lf, op, rf) in &r.predicates {
                    let (of, mf) = if mine_left { (*rf, *lf) } else { (*lf, *rf) };
                    // Read from the other side, the operator turns.
                    let op = match (mine_left, op.as_str()) {
                        (true, "<") => ">",
                        (true, ">") => "<",
                        (true, "≤") => "≥",
                        (true, "≥") => "≤",
                        (_, o) => o,
                    };
                    b.push(format!(
                        "{}::{} {op} {}::{}",
                        other_occ.name,
                        fname(other, of),
                        oname(me.id).unwrap_or_default(),
                        fname(me.id, mf)
                    ));
                }
                blocks.push(lines(b));
            }
            blocks.join("\r\r")
        }
        _ => String::new(),
    }
}

/// Every object, depth first in object order.
pub(crate) fn walk(objs: &[LayoutObject], f: &mut dyn FnMut(&LayoutObject)) {
    for o in objs {
        f(o);
        walk(&o.children, f);
    }
}

fn has_name(objs: &[LayoutObject]) -> bool {
    objs.iter()
        .any(|o| !o.name.is_empty() || has_name(&o.children))
}

/// The `LayoutObjectNames` lines of `objs` (module notes).
pub(crate) fn names(objs: &[LayoutObject], out: &mut Vec<String>) {
    for o in objs {
        let named = !o.name.is_empty();
        if named {
            out.push(o.name.clone());
        }
        let group = o.kind.is_empty() || o.kind == "portal";
        if o.container && (named || (group && has_name(&o.children))) {
            out.push("<".into());
            names(&o.children, out);
            out.push(">".into());
        } else {
            names(&o.children, out);
        }
    }
}

/// Field `fd` of occurrence `oc`.
fn field_of(d: &dyn Design, occs: &[Occurrence], oc: u32, fd: u32) -> Option<Field> {
    let o = occs.iter().find(|o| o.id == oc)?;
    d.fields(o.table).into_iter().find(|f| f.id == fd)
}

/// `occurrence::field`, or a bare field of the context occurrence.
fn resolve(d: &dyn Design, occs: &[Occurrence], name: &str) -> Option<(u32, Field)> {
    resolve_on(d, occs, name, d.context_occurrence())
}

fn resolve_on(
    d: &dyn Design,
    occs: &[Occurrence],
    name: &str,
    ctx: Option<u32>,
) -> Option<(u32, Field)> {
    let (occ, field) = match name.split_once("::") {
        Some((t, f)) => (occs.iter().find(|o| same(&o.name, t))?, f),
        None => (occs.iter().find(|o| Some(o.id) == ctx)?, name),
    };
    let f = d
        .fields(occ.table)
        .into_iter()
        .find(|f| same(&f.name, field))?;
    Some((occ.id, f))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// File `M1` (window `M1`) with `M2` opened by Open File (SCH-05 X10).
    struct Two;

    impl Design for Two {
        fn file_name(&self) -> String {
            "M1".into()
        }
        fn database_names(&self) -> Vec<String> {
            vec!["M1".into(), "M2".into()]
        }
        fn window_names(&self) -> Vec<String> {
            vec!["M1".into()]
        }
        fn all_windows(&self) -> Vec<(String, String)> {
            vec![("M1".into(), "M1".into()), ("M2".into(), "M2".into())]
        }
        fn context_occurrence(&self) -> Option<u32> {
            None
        }
        fn tables(&self) -> Vec<BaseTable> {
            vec![]
        }
        fn occurrences(&self) -> Vec<Occurrence> {
            vec![]
        }
        fn fields(&self, _: u32) -> Vec<Field> {
            vec![]
        }
        fn layouts(&self) -> Vec<Layout> {
            vec![]
        }
        fn layout_objects(&self, _: u32) -> Vec<LayoutObject> {
            vec![]
        }
        fn scripts(&self) -> Vec<(u32, String)> {
            vec![]
        }
        fn value_lists(&self) -> Vec<(u32, String)> {
            vec![]
        }
        fn value_list_items(&self, _: u32) -> Vec<String> {
            vec![]
        }
        fn relationships(&self) -> Vec<Relationship> {
            vec![]
        }
    }

    /// SCH-05 v1.2 X11.
    #[test]
    fn window_names_of_files() {
        let d: &dyn Design = &Two;
        let w = |a: &[&str]| {
            let a: Vec<String> = a.iter().map(|s| s.to_string()).collect();
            call("WindowNames", &a, Some(d))
        };
        assert_eq!(w(&[]), "M1\rM2");
        assert_eq!(w(&[""]), "M1");
        assert_eq!(w(&["M1"]), "M1");
        assert_eq!(w(&["m2"]), "M2");
        assert_eq!(w(&["M3"]), "");
    }
}
