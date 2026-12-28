//! SCH-07 v1.0: custom functions, the catalog `10`.
//!
//! - [`read_custom_functions`] / [`read_custom_function_header`]: the
//!   entries `10/05/<id>` (`10` name, `20` parameter count, `21`
//!   parameter names joined by `;`, `23/05` and `23/06` the formula's two
//!   forms, `24` availability) and the header `10/01` (`00` last id, `04`
//!   count, indexes `01` by name, `03` by id, `07/<id>/10` the names,
//!   `20`).
//! - [`create_custom_function`] (§4 "Writing"), [`update_custom_function`]
//!   (rename, parameters, formula, availability: only what changed is
//!   written) and [`delete_custom_function`] (§2.5). Ids are never reused.
//!
//! The formula bytes are CAL-42a's, made and read by `fmformula`; calls
//! in them name functions by id, so a rename leaves them alone.
//!
//! Choices, each 🔸 or silent in the spec:
//! - the name is checked as a table name (SCH-01 §2.3) among the
//!   functions; parameter names are not checked;
//! - header `20` = `01` is written on the first create;
//! - a modification touches the entry's and the header's `FC` group, as
//!   a table rename does (SCH-01 §2.4).

use std::collections::BTreeMap;

use crate::scripts::{read_cut, write_cut};
use crate::stream::{FileError, Key};
use crate::tables::{
    Author, ENTRIES, HEADER, Items, Meta, NAME, NAME_INDEX, ORDER_INDEX, TableError, add_entry,
    check_name, commit, get, get_text, id_value, items, join, key_number, marker, parse_key_number,
    read_cat, read_meta, remove_under, rename_entry, set_text, touch,
};
use crate::tree::{ItemKey, ItemKind};
use crate::update::Layout;

/// The custom function catalog `10`.
pub const CUSTOM_FUNCTIONS: u8 = 0x10;

const COUNT: u8 = 0x04;
const NAMES: u8 = 0x07;
const FLAG: u8 = 0x20;
const PARAM_COUNT: u8 = 0x20;
const PARAMS: u8 = 0x21;
const FORMULA: u8 = 0x23;
const SOURCE: u8 = 0x05;
const EXEC: u8 = 0x06;
const AVAILABILITY: u8 = 0x24;

/// `20`: `02`, then the parameter count on 2 bytes (`02 0002`).
pub fn encode_param_count(n: u16) -> [u8; 3] {
    let [a, b] = n.to_be_bytes();
    [0x02, a, b]
}

/// The count of an [`encode_param_count`] value.
pub fn parse_param_count(v: &[u8]) -> Option<u16> {
    match *v {
        [0x02, a, b] => Some(u16::from_be_bytes([a, b])),
        _ => None,
    }
}

/// What a custom function is, as written by the dialog.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CfDef {
    /// `10`.
    pub name: String,
    /// `21` split on `;` (`20` is their count).
    pub params: Vec<String>,
    /// `23/05`: the source form (CAL-42a).
    pub source: Vec<u8>,
    /// `23/06`: the executable form.
    pub exec: Vec<u8>,
    /// `24`: `01` « Tous les comptes », `00` « Uniquement les comptes
    /// dotés de tous les privilèges ».
    pub all_accounts: bool,
}

/// One entry `10/05/<id>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustomFunction {
    pub id: u32,
    pub def: CfDef,
    /// `20` as stored (`None` when absent or not in the §2.1 form).
    pub param_count: Option<u16>,
    pub uid: Option<Vec<u8>>,
    pub meta: Meta,
}

/// The header `10/01` (§2.1).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CfHeader {
    /// `00`.
    pub last_id: Option<u32>,
    /// `04`.
    pub count: u32,
    /// `01`: name collation key → id.
    pub by_name: BTreeMap<Key, u32>,
    /// `03`: id (4-byte key) → id.
    pub by_id: BTreeMap<u32, u32>,
    /// `07/<id>/10`: id → name.
    pub names: BTreeMap<u32, String>,
    /// `20` (🔸 `01`).
    pub flag: Option<Vec<u8>>,
    pub uid: Option<Vec<u8>>,
    pub meta: Meta,
}

fn base() -> Vec<Key> {
    vec![vec![CUSTOM_FUNCTIONS]]
}

fn header() -> Vec<Key> {
    join(&base(), &[&[HEADER]])
}

fn header_of(m: &Items) -> CfHeader {
    let c = read_cat(m, &base());
    let n = join(&header(), &[&[NAMES]]);
    let names = m
        .keys()
        .filter(|k| k.full.len() == n.len() + 2 && k.full.starts_with(&n))
        .filter(|k| k.full[n.len() + 1] == [NAME])
        .filter_map(|k| {
            let id = parse_key_number(&k.full[n.len()])?;
            Some((id, get_text(m, &k.full)?))
        })
        .collect();
    CfHeader {
        last_id: c.last_id,
        count: c.count,
        by_name: c.names,
        by_id: c.order,
        names,
        flag: get(m, join(&header(), &[&[FLAG]])).cloned(),
        uid: c.uid,
        meta: c.meta,
    }
}

fn functions_of(m: &Items) -> BTreeMap<u32, CustomFunction> {
    read_cat(m, &base())
        .entries
        .into_values()
        .map(|e| {
            let at = join(
                &base(),
                &[&[ENTRIES], &key_number(e.id).unwrap_or_default()],
            );
            let raw = |k: &[&[u8]]| get(m, join(&at, k)).cloned();
            // A formula over 1000 bytes is cut in pieces (`23/05/00` its
            // length, then `01`, `02`…), as a script's step list.
            let cut = |k: u8| {
                read_cut(m, &join(&at, &[&[FORMULA], &[k]]))
                    .ok()
                    .flatten()
                    .unwrap_or_default()
            };
            let params = get_text(m, &join(&at, &[&[PARAMS]]))
                .map(|t| t.split(';').map(String::from).collect())
                .unwrap_or_default();
            let f = CustomFunction {
                id: e.id,
                def: CfDef {
                    name: e.name,
                    params,
                    source: cut(SOURCE),
                    exec: cut(EXEC),
                    all_accounts: raw(&[&[AVAILABILITY]]).as_deref() == Some(&[1]),
                },
                param_count: raw(&[&[PARAM_COUNT]])
                    .as_deref()
                    .and_then(parse_param_count),
                uid: e.uid,
                meta: read_meta(m, &at),
            };
            (e.id, f)
        })
        .collect()
}

/// The header of the catalog `10`.
pub fn read_custom_function_header(file: &[u8]) -> Result<CfHeader, FileError> {
    Ok(header_of(&crate::tables::items_under(file, &base())?))
}

/// Every custom function of the file, by id.
pub fn read_custom_functions(file: &[u8]) -> Result<BTreeMap<u32, CustomFunction>, FileError> {
    Ok(functions_of(&crate::tables::items_under(file, &base())?))
}

/// Writes `20`, `21`, `23/05`, `23/06` and `24` of entry `e`.
fn write_def(m: &mut Items, e: &[Key], d: &CfDef) -> Result<(), TableError> {
    let n = u16::try_from(d.params.len()).map_err(|_| TableError::NoId)?;
    m.insert(
        ItemKey::value(join(e, &[&[PARAM_COUNT]])),
        encode_param_count(n).to_vec(),
    );
    set_text(m, &join(e, &[&[PARAMS]]), &d.params.join(";"))?;
    let f = join(e, &[&[FORMULA]]);
    marker(m, &f);
    for (k, v) in [(SOURCE, &d.source), (EXEC, &d.exec)] {
        write_cut(m, &join(&f, &[&[k]]), v).map_err(|_| TableError::NoId)?;
    }
    m.insert(
        ItemKey::value(join(e, &[&[AVAILABILITY]])),
        vec![u8::from(d.all_accounts)],
    );
    Ok(())
}

/// The header's copy of the name, `07/<id>/10`.
fn set_header_name(m: &mut Items, id: u32, name: &str) -> Result<(), TableError> {
    let key = key_number(id).ok_or(TableError::NoId)?;
    let n = join(&header(), &[&[NAMES]]);
    marker(m, &n);
    let at = join(&n, &[&key]);
    marker(m, &at);
    set_text(m, &join(&at, &[&[NAME]]), name)?;
    Ok(())
}

/// Adds a custom function (§4 "Writing"): id = `00` + 1, `00` and `04`
/// updated, the index entries `01`, `03` (by id) and `07`, `20` = `01`;
/// the entry with its name, parameters, both formula forms,
/// availability, a new `D8` and the metadata. Returns the id.
pub fn create_custom_function(
    file: &mut Vec<u8>,
    def: &CfDef,
    who: Author<'_>,
    layout: Layout,
) -> Result<u32, TableError> {
    let before = items(file)?;
    let mut m = before.clone();
    let taken = functions_of(&m);
    let name = check_name(&def.name, taken.values().map(|f| f.def.name.as_str()))?;
    let (id, e) = add_entry(&mut m, &base(), 1, &name.name, None, who)?;
    let idv = id_value(id).ok_or(TableError::NoId)?;
    // add_entry files the id at the lowest free position; `03` is keyed by
    // the id itself here.
    let order = join(&header(), &[&[ORDER_INDEX]]);
    m.retain(|k, v| {
        !(k.kind == ItemKind::Value
            && k.full.len() == order.len() + 1
            && k.full.starts_with(&order)
            && *v == idv)
    });
    m.insert(ItemKey::value(join(&order, &[&id.to_be_bytes()])), idv);
    set_header_name(&mut m, id, &name.name)?;
    m.entry(ItemKey::value(join(&header(), &[&[FLAG]])))
        .or_insert_with(|| vec![1]);
    write_def(
        &mut m,
        &e,
        &CfDef {
            name: name.name.clone(),
            ..def.clone()
        },
    )?;
    commit(file, &before, &m, layout)?;
    Ok(id)
}

/// Changes custom function `id` to `def`. A new name renames it (§4 "On
/// rename": `10` in the entry and in `07`, the name index key; the id and
/// the callers stay). Only the keys whose value changes are written:
/// renaming a parameter with its corrected formula changes `21` and
/// `23/05` only (G03).
pub fn update_custom_function(
    file: &mut Vec<u8>,
    id: u32,
    def: &CfDef,
    who: Author<'_>,
    layout: Layout,
) -> Result<(), TableError> {
    let before = items(file)?;
    let mut m = before.clone();
    let all = functions_of(&m);
    let old = all.get(&id).ok_or(TableError::NotFound(id))?;
    let key = key_number(id).ok_or(TableError::NoId)?;
    let e = join(&base(), &[&[ENTRIES], &key]);
    write_def(&mut m, &e, def)?;
    if def.name != old.def.name {
        let others = all.values().filter(|f| f.id != id);
        let name = check_name(&def.name, others.map(|f| f.def.name.as_str()))?.name;
        // Touches the entry and the header.
        rename_entry(&mut m, &base(), id, &old.def.name, &name, who)?;
        set_header_name(&mut m, id, &name)?;
    } else if m != before {
        touch(&mut m, &e, who)?;
    }
    commit(file, &before, &m, layout)?;
    Ok(())
}

/// Deletes custom function `id` (§2.5): its entry and its `01`, `03` and
/// `07` index entries; `04` − 1, `00` kept, so the id is not reused.
pub fn delete_custom_function(
    file: &mut Vec<u8>,
    id: u32,
    who: Author<'_>,
    layout: Layout,
) -> Result<(), TableError> {
    let before = items(file)?;
    let mut m = before.clone();
    let c = read_cat(&m, &base());
    if !c.entries.contains_key(&id) {
        return Err(TableError::NotFound(id));
    }
    let (key, idv) = key_number(id).zip(id_value(id)).ok_or(TableError::NoId)?;
    let h = header();
    for k in [NAME_INDEX, ORDER_INDEX] {
        let ix = join(&h, &[&[k]]);
        m.retain(|i, v| {
            !(i.kind == ItemKind::Value
                && i.full.len() == ix.len() + 1
                && i.full.starts_with(&ix)
                && *v == idv)
        });
    }
    remove_under(&mut m, &join(&h, &[&[NAMES], &key]));
    remove_under(&mut m, &join(&base(), &[&[ENTRIES], &key]));
    m.insert(
        ItemKey::value(join(&h, &[&[COUNT]])),
        c.count.saturating_sub(1).to_be_bytes().to_vec(),
    );
    touch(&mut m, &h, who)?;
    commit(file, &before, &m, layout)?;
    Ok(())
}
