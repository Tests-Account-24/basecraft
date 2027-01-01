//! Taking an add-on out of a file (ADD-01 §2.6, ADD-D1 R15 and R16), and
//! what that would take from the file's own objects: compared through the
//! file's XML (IO-07), which has every kind of object.

use std::collections::BTreeMap;

use fmp12::schema_edit::{EditError, Editor};
use fmstore::xmlimport::{Element, Node, parse};

use crate::{addons_ui::l, clip_names};

/// An object of a file: the table it is a field of (0: not one), its
/// element's name, its id.
type Key = (u32, String, u32);

/// Every object of a file, by what it is.
pub type Items = BTreeMap<Key, Element>;

/// Catalogues whose objects are not an add-on's, or that list others'.
const WITHOUT: [&str; 9] = [
    "PersistentStoreCatalog",
    "BaseDirectoryCatalog",
    "FileAccessCatalog",
    "ExternalDataSourceCatalog",
    "ThemeCatalog",
    "LibraryCatalog",
    "PrivilegeSetsCatalog",
    "ExtendedPrivilegesCatalog",
    "AccountsCatalog",
];

fn elements(e: &Element) -> impl Iterator<Item = &Element> {
    e.children.iter().filter_map(|c| match c {
        Node::El(c) => Some(c),
        Node::Text(_) => None,
    })
}

fn id(e: &Element) -> Option<u32> {
    e.attr("id")?.parse().ok()
}

fn gather(e: &Element, table: u32, out: &mut Items) {
    for c in elements(e).filter(|c| !c.name.ends_with("Reference")) {
        if c.name == "FieldCatalog" {
            let t = c.all("BaseTableReference").next().and_then(id);
            gather(c, t.unwrap_or(0), out);
        } else if let Some(n) = id(c) {
            out.insert((table, c.name.clone(), n), c.clone());
        } else if let Some(n) = c.all("ScriptReference").next().and_then(id) {
            out.insert((table, "Steps".into(), n), c.clone());
        } else {
            gather(c, table, out);
        }
    }
}

/// The objects of `file`.
pub fn items(file: &fmp12::File) -> Result<Items, String> {
    let xml = script::xmlcopy::save_as_xml(file, "f.fmp12", false, false, &WITHOUT)?;
    let root = parse(&xml).map_err(|e| format!("{e:?}"))?;
    let mut out = Items::new();
    gather(&root, 0, &mut out);
    Ok(out)
}

/// What the user knows object `k` as.
fn label(k: &Key, e: &Element) -> String {
    let kind = match k.1.as_str() {
        "BaseTable" => "Table",
        "TableOccurrence" => "Occurrence",
        "Relationship" => l("Lien", "Relationship"),
        "Field" => l("Rubrique", "Field"),
        "Layout" => l("Modèle", "Layout"),
        "Script" | "Steps" => "Script",
        "ValueList" => l("Liste de valeurs", "Value list"),
        "CustomFunction" => l("Fonction personnalisée", "Custom function"),
        "CustomMenu" => l("Menu personnalisé", "Custom menu"),
        "CustomMenuSet" => l("Jeu de menus", "Menu set"),
        other => other,
    };
    let named = |e: &Element, tag: &str| -> Option<String> {
        Some(e.all(tag).next()?.attr("name")?.into())
    };
    let name = match k.1.as_str() {
        "Steps" => named(e, "ScriptReference"),
        _ => e.attr("name").map(String::from),
    };
    let sides = || {
        let sides = elements(e).filter(|c| c.name.ends_with("Table"));
        let names = sides.filter_map(|s| named(s, "TableOccurrenceReference"));
        names.collect::<Vec<_>>().join(" - ")
    };
    format!("{kind} {}", name.unwrap_or_else(sides))
}

fn labels<'a>(all: impl Iterator<Item = (&'a Key, &'a Element)>) -> Vec<String> {
    let mut out: Vec<String> = all.map(|(k, e)| label(k, e)).collect();
    out.sort();
    out.dedup();
    out
}

/// Whether `k` is one of the add-on's objects `own`, or a field added to
/// one of its tables.
fn is_own(own: &Items, k: &Key) -> bool {
    own.contains_key(k) || k.0 != 0 && own.contains_key(&(0, "BaseTable".into(), k.0))
}

/// The add-on's objects `own` that the user changed since, and the fields
/// added to its tables.
pub fn changed(now: &Items, own: &Items) -> Vec<String> {
    labels((now.iter()).filter(|(k, e)| is_own(own, k) && own.get(k) != Some(e)))
}

/// Those of the objects `own`, as installed, that the file `now` still
/// has: a number given again to an object of the user's is not one.
pub fn still(own: &Items, now: &Items) -> Items {
    let uuid = |e: &Element| e.all("UUID").next().map(Element::text);
    (own.iter())
        .filter(|(k, e)| now.get(*k).is_some_and(|n| uuid(n) == uuid(e)))
        .map(|(k, e)| (k.clone(), e.clone()))
        .collect()
}

/// `file` without the add-on's objects `own`. With `purge` off its tables
/// and occurrences stay (ADD-D1 R15).
pub fn without(file: &fmp12::File, own: &Items, purge: bool) -> Result<Vec<u8>, String> {
    let e = |e: fmp12::Error| e.to_string();
    let ids = |kind: &str| -> Vec<u32> {
        let of_kind = own.keys().filter(|k| k.0 == 0 && k.1 == kind);
        of_kind.map(|k| fmp12::store_id(k.2)).collect()
    };
    let gone = ids("Script");
    let scripts = fmp12::scripts::scripts(file).map_err(e)?;
    let b = if gone.is_empty() {
        file.bytes().to_vec()
    } else {
        let kept: Vec<_> = (scripts.into_iter())
            .filter(|s| !gone.contains(&s.id))
            .collect();
        fmp12::scripts_save::save_scripts(file, &kept).map_err(e)?
    };
    let next = file.replaced(b).map_err(e)?;
    let mut ed = Editor::open(&next).map_err(e)?;
    // A table takes its occurrences with it, and they their relationships.
    let done = |r: Result<(), EditError>| match r {
        Ok(()) | Err(EditError::NotFound(_)) => Ok(()),
        Err(e) => Err(e.to_string()),
    };
    for id in ids("Layout") {
        done(ed.delete_layout(id))?;
    }
    for id in ids("Relationship") {
        done(ed.delete_relationship(id))?;
    }
    if purge {
        for id in ids("BaseTable") {
            done(ed.delete_table(id, true))?;
        }
        for id in ids("TableOccurrence") {
            done(ed.delete_occurrence(id))?;
        }
    }
    ed.finish().map_err(e)
}

/// The objects of `before` that are not the add-on's and that `after`, the
/// file without it, has changed or has no more.
pub fn uses(before: &fmp12::File, after: &fmp12::File, own: &Items) -> Result<Vec<String>, String> {
    let (then, now) = (items(before)?, items(after)?);
    let mut out = labels((then.iter()).filter(|(k, e)| !is_own(own, k) && now.get(k) != Some(e)));
    let mine = |kind: &str, id: u32| own.contains_key(&(0, kind.into(), id));
    let more = clip_names::uses(before, after, &mine).map_err(|e| e.to_string())?;
    // « Layout L: what » says more than « Layout L ».
    out.retain(|o| !more.iter().any(|m| m.starts_with(&format!("{o}: "))));
    out.extend(more);
    Ok(out)
}
