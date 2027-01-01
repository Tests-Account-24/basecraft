//! SCH-04 v1.0 §2.2, §2.5: table occurrences and external data sources;
//! SCH-05 v1.0 §2.2: the path list `82` ([`SourcePath`], [`encode_paths`],
//! [`parse_paths`]). Keys `72`, `73`, `74` are not read (opaque).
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
//! - The data source catalog `20` ([`read_sources`], [`add_source`],
//!   [`set_source`], [`delete_source`]):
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
use crate::text::{char_count, decode_text, encode_text};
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
    /// Data source `n` is used by an occurrence or a value list.
    SourceInUse(u32),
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
            Self::SourceInUse(id) => write!(f, "data source {id} is in use"),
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
    Ok(occs_of(&crate::tables::items_under(file, &occ_base())?))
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
        rename_entry(&mut m, &occ_base(), id, &new.name, who)?;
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
    crate::relations::drop_uses(&mut m, &[id]);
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

/// One line of a source's path list (SCH-05 §2.2): the scheme (`file`,
/// `filewin`, `filemac`; empty for a variable), the folder in its stored
/// form ([`SLASH`] for `/`, [`UP`] for `..`; empty for a bare name) and
/// the file name (or the variable's name).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SourcePath {
    pub scheme: String,
    pub dir: String,
    pub name: String,
}

/// `/` and `..` in a stored folder (SCH-05 §2.2).
pub const SLASH: char = '\u{E000}';
pub const UP: char = '\u{E001}';

impl SourcePath {
    /// A `file:` path, as the dialog writes a relative file name.
    pub fn file(name: &str) -> Self {
        Self {
            scheme: "file".into(),
            dir: String::new(),
            name: name.into(),
        }
    }

    /// A line as typed: `file:../ds/dsx.fmp12`, `$$chemin`. A line with
    /// no scheme is a variable when it starts with `$`, else a `file:`
    /// name (🔸).
    pub fn parse(line: &str) -> Self {
        let line = line.trim();
        if line.starts_with('$') {
            return Self {
                name: line.into(),
                ..Self::default()
            };
        }
        let (scheme, rest) = line.split_once(':').unwrap_or(("file", line));
        let (dir, name) = match rest.rsplit_once('/') {
            Some((d, n)) => {
                let segs: Vec<String> = d
                    .split('/')
                    .map(|s| if s == ".." { UP.into() } else { s.into() })
                    .collect();
                (segs.join(&SLASH.to_string()) + &SLASH.to_string(), n)
            }
            None => (String::new(), rest),
        };
        Self {
            scheme: scheme.into(),
            dir,
            name: name.into(),
        }
    }

    /// A variable line (`$$chemin`).
    pub fn is_variable(&self) -> bool {
        self.scheme.is_empty()
    }

    /// The folder with `/` and `..`.
    pub fn folder(&self) -> String {
        self.dir.replace(SLASH, "/").replace(UP, "..")
    }

    /// The line as FileMaker shows it: `file:../ds/dsx.fmp12`, `$$chemin`.
    pub fn display(&self) -> String {
        if self.is_variable() {
            return self.name.clone();
        }
        format!("{}:{}{}", self.scheme, self.folder(), self.name)
    }
}

/// One entry `20/05/<n>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DataSource {
    pub id: u32,
    /// `10`: the source's name.
    pub name: String,
    /// `82`; empty when absent or not in the §2.2 form.
    pub paths: Vec<SourcePath>,
    pub meta: Meta,
}

/// A character count (UTF-16 units), then the text in SCSU XOR-5A; an
/// empty text is the count `00` alone. The count takes 1 byte up to 127,
/// then 2 (`8000` + it) up to 16,383, then `C2` and 2 bytes (🔸 only short
/// ones were seen; SCH-D6 R6).
fn push_counted(out: &mut Vec<u8>, text: &str) -> Option<()> {
    let n = u16::try_from(char_count(text)).ok()?;
    match n {
        0..=0x7F => out.push(n as u8),
        0x80..=0x3FFF => out.extend((0x8000 | n).to_be_bytes()),
        _ => {
            out.push(0xC2);
            out.extend(n.to_be_bytes());
        }
    }
    out.extend(encode_text(text));
    Some(())
}

/// Reads a [`push_counted`] text: the shortest SCSU prefix that holds the
/// counted characters (the byte length is not stored). `short`: a count
/// of 1 byte whatever it is.
fn take_counted(r: &mut &[u8], short: bool) -> Option<String> {
    let (n, rest) = match **r {
        [n, ref rest @ ..] if n < 0x80 || short => (usize::from(n), rest),
        [a @ 0x80..=0xBF, b, ref rest @ ..] => (usize::from(a & 0x3F) << 8 | usize::from(b), rest),
        [0xC2, a, b, ref rest @ ..] => (usize::from(u16::from_be_bytes([a, b])), rest),
        _ => return None,
    };
    let end = if n == 0 {
        0
    } else {
        (1..=rest.len()).find(|&e| decode_text(&rest[..e]).is_ok_and(|t| char_count(&t) == n))?
    };
    let t = decode_text(&rest[..end]).ok()?;
    *r = &rest[end..];
    Some(t)
}

/// The path list `82` (SCH-05 §2.2): a 4-byte count, then per line the
/// scheme (a length byte, XOR-5A; `00` for a variable), the folder and
/// the file name (each a character count, then SCSU XOR-5A). The colon is
/// not stored. `None` for a part over 65,535.
pub fn encode_paths(paths: &[SourcePath]) -> Option<Vec<u8>> {
    let mut out = u32::try_from(paths.len()).ok()?.to_be_bytes().to_vec();
    for p in paths {
        let s = encode_text(&p.scheme);
        out.push(u8::try_from(s.len()).ok()?);
        out.extend(s);
        push_counted(&mut out, &p.dir)?;
        push_counted(&mut out, &p.name)?;
    }
    Some(out)
}

/// Reads an [`encode_paths`] value, or one of BaseCraft 0.1.4 or earlier,
/// whose counts were 1 byte up to 255.
pub fn parse_paths(v: &[u8]) -> Option<Vec<SourcePath>> {
    parse_counted(v, false).or_else(|| parse_counted(v, true))
}

fn parse_counted(v: &[u8], short: bool) -> Option<Vec<SourcePath>> {
    let (n, mut r) = v.split_at_checked(4)?;
    let n = u32::from_be_bytes(n.try_into().ok()?);
    let mut out = Vec::new();
    for _ in 0..n {
        let (&l, rest) = r.split_first()?;
        let (s, rest) = rest.split_at_checked(usize::from(l))?;
        r = rest;
        let scheme = decode_text(s).ok()?;
        let dir = take_counted(&mut r, short)?;
        let name = take_counted(&mut r, short)?;
        out.push(SourcePath { scheme, dir, name });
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
    Ok(sources_of(&crate::tables::items_under(file, &src_base())?))
}

/// The header of the catalog `20` (and its entries, untyped).
pub fn read_source_catalog(file: &[u8]) -> Result<crate::tables::Catalog, FileError> {
    Ok(read_cat(
        &crate::tables::items_under(file, &src_base())?,
        &src_base(),
    ))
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

/// Changes data source `id` (SCH-05 §2.1): its name `10` (and name index,
/// [`rename_entry`]) and its path list `82`. The same values change
/// nothing, a path list read as [`DataSource::paths`] not in the §2.2 form
/// included; keys `72`–`74` are kept as they are.
pub fn set_source(
    file: &mut Vec<u8>,
    id: u32,
    name: &str,
    paths: &[SourcePath],
    who: Author<'_>,
    layout: Layout,
) -> Result<(), GraphError> {
    let before = items(file)?;
    let mut m = before.clone();
    let srcs = sources_of(&m);
    let old = srcs.get(&id).ok_or(GraphError::NoSource(id))?;
    let new = check_name(
        name,
        srcs.values()
            .filter(|s| s.id != id)
            .map(|s| s.name.as_str()),
    )?;
    if new.name != old.name {
        rename_entry(&mut m, &src_base(), id, &new.name, who)?;
    }
    if paths != old.paths {
        let v = encode_paths(paths).ok_or(EncodeError::KeyOverflow)?;
        let e = join(
            &src_base(),
            &[&[ENTRIES], &key_number(id).ok_or(TableError::NoId)?],
        );
        m.insert(ItemKey::value(join(&e, &[&[PATHS]])), v);
    }
    commit(file, &before, &m, layout)?;
    Ok(())
}

/// Deletes data source `id` as an occurrence is deleted
/// ([`delete_occurrence`]): the entry, its name index entry, the order
/// index closed up, `04` − 1, `00` kept, the header touched. Refused while
/// an occurrence or a value list uses it (🔸 what FileMaker does then).
pub fn delete_source(
    file: &mut Vec<u8>,
    id: u32,
    who: Author<'_>,
    layout: Layout,
) -> Result<(), GraphError> {
    let before = items(file)?;
    let mut m = before.clone();
    let c = read_cat(&m, &src_base());
    if !c.entries.contains_key(&id) {
        return Err(GraphError::NoSource(id));
    }
    let used = occs_of(&m)
        .values()
        .any(|o| o.def.is_some_and(|d| d.source == id))
        || crate::valuelists::read_value_lists(file)?
            .values()
            .any(|l| l.def.as_ref().is_some_and(|d| d.data_source == id));
    if used {
        return Err(GraphError::SourceInUse(id));
    }
    let idv = id_value(id).ok_or(TableError::NoId)?;
    let h = join(&src_base(), &[&[HEADER]]);
    let ix = join(&h, &[&[NAME_INDEX]]);
    m.retain(|i, v| {
        !(i.kind == ItemKind::Value
            && i.full.len() == ix.len() + 1
            && i.full.starts_with(&ix)
            && *v == idv)
    });
    let ids: Vec<u32> = c.order.values().copied().filter(|&i| i != id).collect();
    set_order(&mut m, &h, &ids)?;
    remove_under(
        &mut m,
        &join(
            &src_base(),
            &[&[ENTRIES], &key_number(id).ok_or(TableError::NoId)?],
        ),
    );
    m.insert(
        ItemKey::value(join(&h, &[&[COUNT]])),
        c.count.saturating_sub(1).to_be_bytes().to_vec(),
    );
    touch(&mut m, &h, who)?;
    commit(file, &before, &m, layout)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A rename keeps the stored path list, one that is not read included.
    #[test]
    fn a_rename_keeps_the_path_list() {
        let who = Author {
            user: "u",
            account: "a",
        };
        let header = crate::header::Header::new(0x1000);
        let mut f = crate::tree::build_items(header, &[], Layout::default()).unwrap();
        let paths = [SourcePath::parse("file:x")];
        let id = add_source(&mut f, "a", &paths, who, Layout::default()).unwrap();
        let before = items(&f).unwrap();
        let mut m = before.clone();
        let e = join(&src_base(), &[&[ENTRIES], &key_number(id).unwrap()]);
        let at = ItemKey::value(join(&e, &[&[PATHS]]));
        let odd = vec![0, 0, 0, 9, 1];
        m.insert(at.clone(), odd.clone());
        commit(&mut f, &before, &m, Layout::default()).unwrap();
        let shown = read_sources(&f).unwrap()[&id].paths.clone();
        set_source(&mut f, id, "b", &shown, who, Layout::default()).unwrap();
        assert_eq!(read_sources(&f).unwrap()[&id].name, "b");
        assert_eq!(items(&f).unwrap()[&at], odd);
    }
}
