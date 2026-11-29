//! The formula node `t/03/05/f/05` (§2.1): `04` the context occurrence,
//! `05` the source form, `06` the executable form.

use crate::Error;
use fmstore::stream::FullKey;
use fmstore::tables::{id_value, key_number, parse_id_value};
use fmstore::tree::{ItemKey, lookup};
use fmstore::update::{Layout, put};

/// A field's stored formula.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Formula {
    /// The context table occurrence id (1 065 089 = `D00001`).
    pub context: u32,
    pub source: Vec<u8>,
    pub exec: Vec<u8>,
}

/// The node path of field `field` of base table `table`.
pub fn formula_path(table: u32, field: u32) -> Option<FullKey> {
    Some(vec![
        key_number(table)?,
        vec![0x03],
        vec![0x05],
        key_number(field)?,
        vec![0x05],
    ])
}

fn store(e: impl std::fmt::Display) -> Error {
    Error::Store(e.to_string())
}

/// The formula of a field, `None` when it has none (no `06`).
pub fn read_formula(file: &[u8], table: u32, field: u32) -> Result<Option<Formula>, Error> {
    let path = formula_path(table, field).ok_or(Error::Unsupported("id"))?;
    let get = |k: u8| lookup(file, &path, &[k]).map_err(store);
    let Some(exec) = get(0x06)? else {
        return Ok(None);
    };
    let context = get(0x04)?.ok_or(Error::Malformed("formula without 04"))?;
    Ok(Some(Formula {
        context: parse_id_value(&context).ok_or(Error::Malformed("context occurrence"))?,
        source: get(0x05)?.unwrap_or_default(),
        exec,
    }))
}

/// Writes a field's formula in place: the node marker (a no-op when the
/// node exists), then `04`, `05` and `06`. 🔸 The field entry itself is
/// the caller's (SCH-02); this does not check that it exists.
pub fn write_formula(file: &mut Vec<u8>, table: u32, field: u32, f: &Formula) -> Result<(), Error> {
    let path = formula_path(table, field).ok_or(Error::Unsupported("id"))?;
    let at = |k: u8| ItemKey::value([&path[..], &[vec![k]]].concat());
    let context = id_value(f.context).ok_or(Error::Unsupported("occurrence id"))?;
    put(
        file,
        ItemKey::marker(path.clone()),
        vec![],
        Layout::default(),
    )
    .map_err(store)?;
    for (k, v) in [
        (0x04, context),
        (0x05, f.source.clone()),
        (0x06, f.exec.clone()),
    ] {
        put(file, at(k), v, Layout::default()).map_err(store)?;
    }
    Ok(())
}
