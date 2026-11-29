//! SCH-04 v1.0 §2.2, §2.5: table occurrences and external data sources.
//!
//! - [`OccDef`]: the 35-byte definition `02` of `03/11/05/<occ>`: data
//!   source, base table, graph box, the 8 unidentified bytes (opaque, kept)
//!   and the box colour.
//! - [`read_occurrences`]: every entry with its name, definition and `FB`
//!   node (other occurrence → relationship). The header (last id, count,
//!   name index, order index) is [`crate::tables::read_catalog`] on
//!   [`OCCURRENCES`].
//! - [`create_occurrence`] / [`rename_occurrence`] / [`delete_occurrence`].
//!   The order index has the **newest occurrence at position 1**, the
//!   others shifted down (§2.2); chosen: a deletion closes the gap.
//!   Deleting an occurrence deletes its relationships (chosen: FileMaker
//!   allows no relationship without both ends) and resyncs the derived
//!   structures ([`crate::relations`]).
//! - The data source catalog `20` ([`read_sources`], [`add_source`]):
//!   header `00` / `04` / name index `01` / order index `03` (chosen: as
//!   SCH-01, the lowest free position) / `FC…`; entries `20/05/<n>` with
//!   name `10` and path list `82`. 🔸 Header key `07` is not written.
//!
//! Choices, each 🔸 in the spec:
//! - a table occurrence `FB` is a node (§2.2); SCH-01's 4-byte `FB` value
//!   is not written on occurrences, and an occurrence without relationships
//!   has no `FB`;
//! - the base table is written as a length-prefixed key: with a 3-byte
//!   table key the definition would be 36 bytes (never observed);
//! - a new occurrence from [`create_occurrence`] gets the unidentified
//!   bytes `00000050 00000000` (added in the graph tab, T11), one made with
//!   its table ([`crate::tables::create_table`]) gets zeros.

use std::collections::BTreeMap;
use std::fmt;

use crate::records::RecordError;
use crate::stream::{EncodeError, FileError, FullKey, Key};
use crate::tables::{
    Author, COUNT, ENTRIES, FB, FIRST_OCCURRENCE_ID, HEADER, Items, Meta, NAME, NAME_INDEX,
    NameError, OCCURRENCES, ORDER_INDEX, TABLES, TableError, add_entry, check_name, commit, get,
    get_text, id_value, items, join, key_number, marker, parse_id_value, parse_key_number,
    read_cat, read_meta, remove_under, rename_entry, touch,
};
use crate::text::{decode_text, encode_text};
use crate::tree::{ItemKey, ItemKind};
use crate::update::{Layout, UpdateError};

/// Length of the definition `02` (§2.2).
pub const DEF_LEN: usize = 35;
/// The default box colour, grey (§2.2).
pub const DEFAULT_COLOR: [u8; 4] = [0x78, 0x78, 0x78, 0xFF];
/// The box observed for a table's first occurrence: 20, 20, 131, 111.
pub const DEFAULT_FRAME: [f32; 4] = [20.0, 20.0, 131.0, 111.0];
/// The unidentified bytes of an occurrence added in the graph tab (T11).
pub const GRAPH_ADDED: [u8; 8] = [0, 0, 0, 0x50, 0, 0, 0, 0];
/// The external data source catalog `20` (§2.5).
pub const SOURCES: u8 = 0x20;
/// Key `82` of a source entry: its path list.
const PATHS: u8 = 0x82;
const DEF: u8 = 0x02;
pub(crate) const ROUTES: u8 = 0x08;
pub(crate) const USES: u8 = 0x0E;

/// `n` written length-prefixed (§2.1): a length byte, then [`id_value`]
/// (`04 03 D00002`, `02 01 07`).
pub fn lp(n: u32) -> Option<Vec<u8>> {
    let v = id_value(n)?;
    Some([&[v.len() as u8][..], &v].concat())
}

/// Reads an [`lp`] at the start of `b`: the number and the rest.
pub fn take_lp(b: &[u8]) -> Option<(u32, &[u8])> {
    let (&l, r) = b.split_first()?;
    let (v, rest) = r.split_at_checked(usize::from(l))?;
    Some((parse_id_value(v)?, rest))
}

/// Reads an [`id_value`] at the start of `b`.
fn take_id(b: &[u8]) -> Option<(u32, &[u8])> {
    let (&l, r) = b.split_first()?;
    let (k, rest) = r.split_at_checked(usize::from(l))?;
    Some((parse_key_number(k)?, rest))
}

/// The definition `02` of an occurrence (§2.2).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OccDef {
    /// 0 for this file, *n* for entry *n* of the catalog `20`.
    pub source: u32,
    /// The base table, in the source's file.
    pub table: u32,
    /// Left, top, width, height, in points.
    pub frame: [f32; 4],
    /// 🔸 Not identified, kept as stored.
    pub unknown: [u8; 8],
    /// R, G, B, A.
    pub color: [u8; 4],
}

impl OccDef {
    /// An occurrence of `table` in `source`, at [`DEFAULT_FRAME`], grey,
    /// the unidentified bytes zero.
    pub fn new(source: u32, table: u32) -> Self {
        Self {
            source,
            table,
            frame: DEFAULT_FRAME,
            unknown: [0; 8],
            color: DEFAULT_COLOR,
        }
    }

    /// `02 | id(source) | lp(table) | 4 × f32 BE | 8 bytes | RGBA`.
    pub fn parse(v: &[u8]) -> Option<Self> {
        let (&2, r) = v.split_first()? else {
            return None;
        };
        let (source, r) = take_id(r)?;
        let (table, r) = take_lp(r)?;
        let r: &[u8; 28] = r.try_into().ok()?;
        let mut frame = [0f32; 4];
        for (i, f) in frame.iter_mut().enumerate() {
            *f = f32::from_be_bytes([r[4 * i], r[4 * i + 1], r[4 * i + 2], r[4 * i + 3]]);
        }
        let mut unknown = [0; 8];
        unknown.copy_from_slice(&r[16..24]);
        let mut color = [0; 4];
        color.copy_from_slice(&r[24..]);
        Some(Self {
            source,
            table,
            frame,
            unknown,
            color,
        })
    }

    /// The stored bytes; `None` when an id has no key form.
    pub fn encode(&self) -> Option<Vec<u8>> {
        let mut out = vec![DEF];
        out.extend(id_value(self.source)?);
        out.extend(lp(self.table)?);
        for f in self.frame {
            out.extend_from_slice(&f.to_be_bytes());
        }
        out.extend_from_slice(&self.unknown);
        out.extend_from_slice(&self.color);
        Some(out)
    }
}

/// One entry `03/11/05/<occ>`.
#[derive(Debug, Clone, PartialEq)]
pub struct Occurrence {
    pub id: u32,
    /// `10`.
    pub name: String,
    /// `02`; `None` when absent or not in the §2.2 form.
    pub def: Option<OccDef>,
    /// `FB`: other occurrence → relationship id.
    pub relations: BTreeMap<u32, u32>,
    pub meta: Meta,
}

/// The message of the « Ajouter un lien » dialog shown for a cycle
/// (SCH-04 §2.4, V08).
pub const CYCLE_MESSAGE: &str = "Il ne peut y avoir plus d'un chemin d'accès relationnel entre deux tables du graphique. Une autre occurrence de l'une des tables doit être ajoutée au graphique.";

/// Why an occurrence or relationship operation failed. The file is then
/// unchanged, except inside [`TableError::Update`] (🔸 STO-05).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GraphError {
    Table(TableError),
    Record(RecordError),
    NoOccurrence(u32),
    NoRelationship(u32),
    /// No data source `n` in the catalog `20`.
    NoSource(u32),
    /// No local base table with this id.
    NoTable(u32),
    /// A relationship needs two different occurrences.
    SameOccurrence,
    /// The two occurrences are already joined by a path: FileMaker allows
    /// one path between two occurrences (§2.2).
    Cycle(u32, u32),
    /// A relationship needs at least one criterion.
    NoCriteria,
    /// A sort entry names an occurrence other than its sorted side.
    BadSort,
}

impl fmt::Display for GraphError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Table(e) => e.fmt(f),
            Self::Record(e) => write!(f, "{e:?}"),
            Self::NoOccurrence(id) => write!(f, "no occurrence {id}"),
            Self::NoRelationship(id) => write!(f, "no relationship {id}"),
            Self::NoSource(id) => write!(f, "no data source {id}"),
            Self::NoTable(id) => write!(f, "no table {id}"),
            Self::SameOccurrence => f.write_str("a relationship joins two occurrences"),
            Self::Cycle(..) => f.write_str(CYCLE_MESSAGE),
            Self::NoCriteria => f.write_str("a relationship needs a criterion"),
            Self::BadSort => f.write_str("a sort entry names the wrong occurrence"),
        }
    }
}

impl std::error::Error for GraphError {}

macro_rules! via_table {
    ($($t:ty),*) => {$(
        impl From<$t> for GraphError {
            fn from(e: $t) -> Self {
                Self::Table(e.into())
            }
        }
    )*};
}
via_table!(TableError, NameError, FileError, EncodeError, UpdateError);

impl From<RecordError> for GraphError {
    fn from(e: RecordError) -> Self {
        Self::Record(e)
    }
}

pub(crate) fn occ_base() -> Vec<Key> {
    vec![vec![OCCURRENCES[0]], vec![OCCURRENCES[1]]]
}

pub(crate) fn occ_header() -> FullKey {
    join(&occ_base(), &[&[HEADER]])
}

pub(crate) fn occ_entry(id: u32) -> Option<FullKey> {
    Some(join(&occ_base(), &[&[ENTRIES], &key_number(id)?]))
}

/// The occurrences in `m`.
pub(crate) fn occs_of(m: &Items) -> BTreeMap<u32, Occurrence> {
    let c = read_cat(m, &occ_base());
    c.entries
        .into_values()
        .filter_map(|e| {
            let at = occ_entry(e.id)?;
            let fb = join(&at, &[&[FB]]);
            let relations = m
                .iter()
                .filter(|(k, _)| k.kind == ItemKind::Value && k.full.len() == fb.len() + 1)
                .filter(|(k, _)| k.full.starts_with(&fb))
                .filter_map(|(k, v)| {
                    Some((parse_key_number(&k.full[fb.len()])?, parse_id_value(v)?))
                })
                .collect();
            Some((
                e.id,
                Occurrence {
                    id: e.id,
                    name: e.name,
                    def: e.link.as_deref().and_then(OccDef::parse),
                    relations,
                    meta: e.meta,
                },
            ))
        })
        .collect()
}

/// Every occurrence of the file, by id.
pub fn read_occurrences(file: &[u8]) -> Result<BTreeMap<u32, Occurrence>, FileError> {
    Ok(occs_of(&items(file)?))
}

/// Rewrites the order index of catalog header `h`: `ids[0]` at position 1.
fn set_order(m: &mut Items, h: &[Key], ids: &[u32]) -> Result<(), GraphError> {
    let ix = join(h, &[&[ORDER_INDEX]]);
    remove_under(m, &ix);
    marker(m, &ix);
    for (pos, &id) in (1u32..).zip(ids) {
        let v = id_value(id).ok_or(TableError::NoId)?;
        m.insert(ItemKey::value(join(&ix, &[&pos.to_be_bytes()])), v);
    }
    Ok(())
}

/// Adds occurrence `name` with `def` to `m` (§2.6): the entry with `10`,
/// `02`, `D8`, `FC…`; header `00`, `04`, the name index, and the new
/// occurrence at order position 1. No checks.
pub(crate) fn add_occurrence(
    m: &mut Items,
    name: &str,
    def: &OccDef,
    who: Author<'_>,
) -> Result<u32, GraphError> {
    let (id, e) = add_entry(m, &occ_base(), FIRST_OCCURRENCE_ID, name, None, who)?;
    m.insert(
        ItemKey::value(join(&e, &[&[DEF]])),
        def.encode().ok_or(TableError::NoId)?,
    );
    let order = read_cat(m, &occ_base()).order;
    let ids: Vec<u32> = std::iter::once(id)
        .chain(order.values().copied().filter(|&i| i != id))
        .collect();
    set_order(m, &occ_header(), &ids)?;
    Ok(id)
}

fn check_source(m: &Items, def: &OccDef) -> Result<(), GraphError> {
    if def.source == 0 {
        let tables = read_cat(m, &[vec![TABLES[0]], vec![TABLES[1]]]);
        if !tables.entries.contains_key(&def.table) {
            return Err(GraphError::NoTable(def.table));
        }
    } else if !sources_of(m).contains_key(&def.source) {
        return Err(GraphError::NoSource(def.source));
    }
    Ok(())
}

/// Adds occurrence `name` with `def` (§2.6 "Add an occurrence"): the name
/// is checked as a table name among the occurrences (SCH-01 §2.3, a
/// warning does not stop it), the base table must exist (local) or the
/// source be in the catalog `20` (external; its table is not checked).
pub fn create_occurrence(
    file: &mut Vec<u8>,
    name: &str,
    def: &OccDef,
    who: Author<'_>,
    layout: Layout,
) -> Result<u32, GraphError> {
    let before = items(file)?;
    let mut m = before.clone();
    let occs = occs_of(&m);
    let name = check_name(name, occs.values().map(|o| o.name.as_str()))?;
    check_source(&m, def)?;
    let id = add_occurrence(&mut m, &name.name, def, who)?;
    commit(file, &before, &m, layout)?;
    Ok(id)
}

/// Renames occurrence `id`: `10`, its metadata and its name index key. The
/// same name changes nothing.
pub fn rename_occurrence(
    file: &mut Vec<u8>,
    id: u32,
    name: &str,
    who: Author<'_>,
    layout: Layout,
) -> Result<crate::tables::Name, GraphError> {
    let before = items(file)?;
    let mut m = before.clone();
    let occs = occs_of(&m);
    let old = occs
        .get(&id)
        .ok_or(GraphError::NoOccurrence(id))?
        .name
        .clone();
    let new = check_name(
        name,
        occs.values()
            .filter(|o| o.id != id)
            .map(|o| o.name.as_str()),
    )?;
    if new.name != old {
        rename_entry(&mut m, &occ_base(), id, &old, &new.name, who)?;
        commit(file, &before, &m, layout)?;
    }
    Ok(new)
}

/// Deletes occurrence `id`: its relationships first
/// ([`crate::relations::delete_relationship`]'s changes), then the entry,
/// its index entries (the order index closes up), `04` − 1, `00` kept, the
/// header touched, and the derived structures resynced.
pub fn delete_occurrence(
    file: &mut Vec<u8>,
    id: u32,
    who: Author<'_>,
    layout: Layout,
) -> Result<(), GraphError> {
    let before = items(file)?;
    let mut m = before.clone();
    let c = read_cat(&m, &occ_base());
    if !c.entries.contains_key(&id) {
        return Err(GraphError::NoOccurrence(id));
    }
    let rels = crate::relations::rels_of(&m);
    for r in rels
        .rels
        .values()
        .filter(|r| r.def.occ1 == id || r.def.occ2 == id)
    {
        crate::relations::remove_rel(&mut m, r.id, who)?;
    }
    let idv = id_value(id).ok_or(TableError::NoId)?;
    let h = occ_header();
    let ix = join(&h, &[&[NAME_INDEX]]);
    m.retain(|i, v| {
        !(i.kind == ItemKind::Value
            && i.full.len() == ix.len() + 1
            && i.full.starts_with(&ix)
            && *v == idv)
    });
    let ids: Vec<u32> = c.order.values().copied().filter(|&i| i != id).collect();
    set_order(&mut m, &h, &ids)?;
    remove_under(&mut m, &occ_entry(id).ok_or(TableError::NoId)?);
    m.insert(
        ItemKey::value(join(&h, &[&[COUNT]])),
        c.count.saturating_sub(1).to_be_bytes().to_vec(),
    );
    touch(&mut m, &h, who)?;
    crate::relations::sync(&mut m, who)?;
    commit(file, &before, &m, layout)?;
    Ok(())
}

/// One path of a source's list (§2.5): scheme, the byte after it (🔸
/// `00` observed) and the path text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourcePath {
    pub scheme: String,
    pub flag: u8,
    pub path: String,
}

impl SourcePath {
    /// A `file:` path, as the dialog writes a relative file name.
    pub fn file(path: &str) -> Self {
        Self {
            scheme: "file".into(),
            flag: 0,
            path: path.into(),
        }
    }

    /// `file:path` as FileMaker shows it.
    pub fn display(&self) -> String {
        format!("{}:{}", self.scheme, self.path)
    }
}

/// One entry `20/05/<n>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DataSource {
    pub id: u32,
    /// `10`: the file name without extension.
    pub name: String,
    /// `82`; empty when absent or not in the §2.5 form.
    pub paths: Vec<SourcePath>,
    pub meta: Meta,
}

/// The path list `82`: a 4-byte count, then per path a length byte and
/// the masked scheme, the flag byte, a length byte and the masked path.
/// `None` for a text over 255 stored bytes (🔸 never observed).
pub fn encode_paths(paths: &[SourcePath]) -> Option<Vec<u8>> {
    let mut out = (paths.len() as u32).to_be_bytes().to_vec();
    for p in paths {
        let (s, t) = (encode_text(&p.scheme), encode_text(&p.path));
        out.push(u8::try_from(s.len()).ok()?);
        out.extend(s);
        out.push(p.flag);
        out.push(u8::try_from(t.len()).ok()?);
        out.extend(t);
    }
    Some(out)
}

/// Reads an [`encode_paths`] value.
pub fn parse_paths(v: &[u8]) -> Option<Vec<SourcePath>> {
    let (n, mut r) = v.split_at_checked(4)?;
    let n = u32::from_be_bytes(n.try_into().ok()?);
    let text = |r: &mut &[u8]| -> Option<String> {
        let (&l, rest) = r.split_first()?;
        let (t, rest) = rest.split_at_checked(usize::from(l))?;
        *r = rest;
        decode_text(t).ok()
    };
    let mut out = Vec::new();
    for _ in 0..n {
        let scheme = text(&mut r)?;
        let (&flag, rest) = r.split_first()?;
        r = rest;
        let path = text(&mut r)?;
        out.push(SourcePath { scheme, flag, path });
    }
    r.is_empty().then_some(out)
}

fn src_base() -> Vec<Key> {
    vec![vec![SOURCES]]
}

fn sources_of(m: &Items) -> BTreeMap<u32, DataSource> {
    let base = src_base();
    read_cat(m, &base)
        .entries
        .into_values()
        .map(|e| {
            let at = join(&base, &[&[ENTRIES], &key_number(e.id).unwrap_or_default()]);
            let paths = get(m, join(&at, &[&[PATHS]]))
                .and_then(|v| parse_paths(v))
                .unwrap_or_default();
            let name = get_text(m, &join(&at, &[&[NAME]])).unwrap_or(e.name);
            let meta = read_meta(m, &at);
            (
                e.id,
                DataSource {
                    id: e.id,
                    name,
                    paths,
                    meta,
                },
            )
        })
        .collect()
}

/// The external data sources (catalog `20`), by id; the header is
/// [`read_source_catalog`].
pub fn read_sources(file: &[u8]) -> Result<BTreeMap<u32, DataSource>, FileError> {
    Ok(sources_of(&items(file)?))
}

/// The header of the catalog `20` (and its entries, untyped).
pub fn read_source_catalog(file: &[u8]) -> Result<crate::tables::Catalog, FileError> {
    Ok(read_cat(&items(file)?, &src_base()))
}

/// Adds data source `name` with `paths` (§2.5): the catalog `20` header
/// and entry `20/05/<n>`, *n* from 1. The name follows SCH-01 §2.3 among
/// the sources. Returns *n*, the occurrence's [`OccDef::source`].
pub fn add_source(
    file: &mut Vec<u8>,
    name: &str,
    paths: &[SourcePath],
    who: Author<'_>,
    layout: Layout,
) -> Result<u32, GraphError> {
    let before = items(file)?;
    let mut m = before.clone();
    let srcs = sources_of(&m);
    let name = check_name(name, srcs.values().map(|s| s.name.as_str()))?;
    let v = encode_paths(paths).ok_or(EncodeError::KeyOverflow)?;
    let (id, e) = add_entry(&mut m, &src_base(), 1, &name.name, None, who)?;
    m.insert(ItemKey::value(join(&e, &[&[PATHS]])), v);
    commit(file, &before, &m, layout)?;
    Ok(id)
}
