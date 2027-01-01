//! What a package has no form for (ADD-01 §2.4: no catalogue for it, or a
//! content IO-07 gives no form of): listed when the package is made, so that
//! its author knows.

use std::collections::BTreeMap;

use super::{AddonError, schema};
use crate::fields::{Field, Kind as FieldKind, read_fields};
use crate::layouts::{self, Object};
use crate::tables;
use crate::{customfunctions, menus, relations, scripts, themes, valuelists};

/// The auto-enter bits (W5) without a form: lookup, furigana.
const AUTO_LOST: u16 = 0x0440;
/// The validation bits (W7) without a form: value list, calculation,
/// message, numeric only, time of day.
const CHECK_LOST: u16 = 0xD180;

/// The items of `file` a package leaves out, whole or in part.
pub(super) fn left_out(file: &[u8]) -> Result<Vec<String>, AddonError> {
    let mut out = vec![];
    for l in valuelists::read_value_lists(file)
        .map_err(schema)?
        .into_values()
    {
        out.push(format!("value list {}", l.name));
    }
    for f in customfunctions::read_custom_functions(file)
        .map_err(schema)?
        .into_values()
    {
        out.push(format!("custom function {}", f.def.name));
    }
    let own = |id: &u32| *id > menus::STANDARD_MENUS.len() as u32;
    for (id, m) in menus::read_menus(file).map_err(schema)? {
        if own(&id) {
            out.push(format!("custom menu {}", m.name));
        }
    }
    for (id, s) in menus::read_menu_sets(file).map_err(schema)? {
        if id != menus::STANDARD_SET {
            out.push(format!("custom menu set {}", s.name));
        }
    }
    for s in crate::occurrences::read_sources(file)
        .map_err(schema)?
        .into_values()
    {
        out.push(format!("external data source {}", s.name));
    }
    fields(file, &mut out)?;
    let occs = tables::read_catalog(file, &tables::OCCURRENCES).map_err(schema)?;
    let occ = |id: u32| occs.entries.get(&id).map_or("", |o| o.name.as_str());
    for r in relations::read_relationships(file)
        .map_err(schema)?
        .rels
        .into_values()
    {
        if !r.def.sort1.is_empty() || !r.def.sort2.is_empty() {
            let (a, b) = (occ(r.def.occ1), occ(r.def.occ2));
            out.push(format!("relationship {a} - {b}: sort order"));
        }
    }
    for s in scripts::read_scripts(file).map_err(schema)?.into_values() {
        if s.kind() == scripts::Kind::Folder {
            out.push(format!("script folder {}", s.name));
        }
    }
    on_layouts(file, &mut out)?;
    Ok(out)
}

fn fields(file: &[u8], out: &mut Vec<String>) -> Result<(), AddonError> {
    let all = tables::read_catalog(file, &tables::TABLES).map_err(schema)?;
    for t in all.entries.values() {
        for f in read_fields(file, t.id).map_err(schema)?.list() {
            let external =
                crate::containers::external_folder(file, t.id, f.id).is_ok_and(|p| p.is_some());
            let lost = field_lost(f, external);
            if !lost.is_empty() {
                out.push(format!("field {}::{}: {}", t.name, f.name, lost.join(", ")));
            }
        }
    }
    Ok(())
}

fn field_lost(f: &Field, external: bool) -> Vec<&'static str> {
    use crate::options::AutoValue::{ModificationName, ModificationTime};
    let o = f.options();
    let summary = f.definition.and_then(|d| d.kind()) == Some(FieldKind::Summary);
    let value = matches!(o.auto_value(), Some(ModificationName | ModificationTime));
    // SCH-03 §2.4: W5 `0020` is off only to evaluate all the same, in a
    // formula with a field (its occurrence: a 3-byte key, `03 D0`…).
    let calculated = f.definition.and_then(|d| d.kind()) == Some(FieldKind::Calculation);
    let source = f.formula.iter().filter(|(k, _)| k.full == [vec![5]]);
    let fields = (source.map(|s| s.1)).any(|v| v.windows(2).any(|w| w == [0x03, 0xD0]));
    let always = calculated && fields && o.word(5) & 0x0020 == 0;
    [
        (summary, "summary"),
        (always, "evaluated even when its fields are empty"),
        (o.word(5) & 0x0400 != 0, "lookup"),
        (o.word(5) & AUTO_LOST & !0x0400 != 0 || value, "auto-enter"),
        (o.word(7) & CHECK_LOST != 0, "validation"),
        (external, "external container storage"),
    ]
    .into_iter()
    .filter_map(|(lost, what)| lost.then_some(what))
    .collect()
}

fn on_layouts(file: &[u8], out: &mut Vec<String>) -> Result<(), AddonError> {
    let triggers = crate::triggers::read_triggers(file).map_err(schema)?;
    let all = themes::read_theme_catalogue(file).map_err(schema)?;
    let plain = themes::basecraft_theme().name;
    let mut used: BTreeMap<u32, &str> = BTreeMap::new();
    for (id, l) in layouts::read_layouts(file).map_err(schema)? {
        match l.kind() {
            layouts::Kind::Layout => {}
            layouts::Kind::Folder => {
                out.push(format!("layout folder {}", l.name));
                continue;
            }
            _ => continue,
        }
        if let Some(t) = l
            .theme
            .and_then(|t| all.get(&t))
            .filter(|t| t.name != plain)
        {
            used.insert(t.id, &t.name);
        }
        if triggers.contains_key(&(id, None)) {
            out.push(format!("layout {}: script triggers", l.name));
        }
        let sorted = [
            layouts::PART_SUB_SUMMARY_ABOVE,
            layouts::PART_SUB_SUMMARY_BELOW,
        ];
        let mut parts = l.parts.iter().flatten().filter_map(layouts::Part::kind);
        if parts.any(|k| sorted.contains(&k)) {
            let what = "sub-summary part: the field it is sorted by";
            out.push(format!("layout {}: {what}", l.name));
        }
        for o in layouts::read_objects(file, id).map_err(schema)?.objects {
            let lost = object_lost(&o, triggers.contains_key(&(id, Some(o.id))));
            if !lost.is_empty() {
                let kind = crate::xmlcopy::object_type(&o);
                let name = (o.name.as_deref()).map_or(String::new(), |n| format!(" “{n}”"));
                let n = o.id;
                let lost = lost.join(", ");
                out.push(format!("layout {}: {kind} {n}{name}: {lost}", l.name));
            }
        }
    }
    out.extend(used.values().map(|t| format!("theme {t}")));
    Ok(())
}

fn object_lost(o: &Object, triggers: bool) -> Vec<&'static str> {
    use layouts::*;
    let held = [
        OBJ_TEXT,
        OBJ_FIELD,
        OBJ_LINE,
        OBJ_RECTANGLE,
        OBJ_GROUP,
        OBJ_PORTAL,
        OBJ_BUTTON,
    ];
    if !held.contains(&o.kind) {
        return vec!["its own settings"];
    }
    let button = o.kind == OBJ_BUTTON;
    let step = o.step.as_ref().filter(|s| s.code != 0);
    let action = step.is_some_and(|s| {
        s.code != scripts::PERFORM_SCRIPT
            || !matches!(s.reference, Some(scripts::ObjRef::Object(_)))
    });
    let icon = o.button_icon().is_some_and(|i| i.icon.is_some());
    let shown = o.field.as_ref().and_then(|f| f.repetitions);
    let across = shown.is_some_and(|n| shown_repetitions(n).1);
    let format = o.format.is_some() && o.format != new_format(o.kind);
    [
        (
            button && o.text.as_deref().is_some_and(|t| !t.is_empty()),
            "label",
        ),
        (button && action, "action"),
        (icon, "icon"),
        (o.hide.is_some(), "hide condition"),
        (!o.conditions.is_empty(), "conditional formatting"),
        (o.placeholder.is_some(), "placeholder text"),
        (o.entry_calc.is_some(), "entry condition"),
        (o.styled.is_some(), "text styles"),
        (!o.text_calcs.is_empty(), "layout calculations"),
        (format, "data format"),
        (triggers, "script triggers"),
        (across, "repetitions side by side"),
    ]
    .into_iter()
    .filter_map(|(lost, what)| lost.then_some(what))
    .collect()
}
