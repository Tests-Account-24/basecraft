//! SCH-04 v1.2 §2.2–§2.4, §2.6: the relationship graph and related
//! records.
//!
//! - [`RelDef`]: entry `03/FB/05/<n>`: the definition `02` (occurrences,
//!   both sorts, the option flags) and the criteria `03/<i>`.
//! - [`read_relationships`], [`create_relationship`],
//!   [`update_relationship`], [`delete_relationship`]. Ids are never
//!   reused: header `00` keeps the last one.
//! - Kept consistent on every change by [`sync`], rebuilt from the
//!   relationships:
//!   - the route table `03/11/01/08/<from>/<to>` = the first relationship
//!     on the path. FileMaker allows one path between two occurrences, so
//!     the graph is a forest and a relationship that would close a cycle is
//!     refused ([`GraphError::Cycle`]); multi-hop routes follow the tree
//!     (the §2.2 example), 🔸 beyond it not observed;
//!   - `FB` in each occurrence: other occurrence → relationship; an
//!     occurrence whose `FB` changes is touched (`FC…`);
//!   - the use nodes `03/11/01/0E/<table>`: `<field>/00` = `03 21` +
//!     the field, and the empty nodes `00/<field>/<occ>/<other>`, for each
//!     match field and sort field (chosen: `×` criteria count too). Only
//!     local occurrences whose base table exists get them. 🔸 Chosen: a
//!     `00` value is removed with its last use; CAL-03's own use nodes are
//!     not known here and are left alone, except entries of exactly these
//!     two shapes.
//! - Related records ([`related`], [`resolve`], [`cascade`]) are pure
//!   functions over [`TableData`]; [`delete_record_cascade`] applies the
//!   cascade to a file, chaining across relationships (V09) and through
//!   every occurrence of each deleted record's table (V10).
//! - A cycle is refused with FileMaker's message; [`link_via_new_occurrence`]
//!   is the dialog's *OK* (a new occurrence named by
//!   [`proposed_occurrence_name`]).

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

use cal02::{Locale, Number, compare_text, text_to_number};

use crate::fields::{DataType, read_fc};
use crate::occurrences::{
    GraphError, OccDef, ROUTES, USES, create_occurrence, lp, occ_entry, occ_header, occs_of,
    take_lp,
};
use crate::record::{Record, record_of};
use crate::records::{delete_record, record_ids, record_path};
use crate::stream::{FileError, FullKey, Key};
use crate::tables::{
    Author, COUNT, ENTRIES, FB, HEADER, Items, Meta, TABLES, TableError, commit, get, id_value,
    items, join, key_number, marker, new_uid, parse_key_number, read_cat, read_meta, remove_under,
    touch,
};
use crate::tree::{ItemKey, ItemKind};
use crate::update::Layout;

/// The relationship catalog `03/FB`.
pub const RELATIONSHIPS: [u8; 2] = [0x03, 0xFB];
/// Option flags (§2.3). Delete related records of occurrence 2 when one of
/// occurrence 1 is deleted.
pub const DELETE_2: u32 = 0x01;
/// The same, records of occurrence 1.
pub const DELETE_1: u32 = 0x02;
/// Allow creation of records of occurrence 2 through the relationship.
pub const CREATE_2: u32 = 0x10;
pub const CREATE_1: u32 = 0x20;
/// Sort the records of occurrence 2 ([`RelDef::sort2`]).
pub const SORT_2: u32 = 0x40;
pub const SORT_1: u32 = 0x80;
/// Bytes 9–18 of a sort entry as observed (🔸 repetition, value list,
/// summary field…).
pub const SORT_MID: [u8; 10] = [0x00, 0x01, 0x02, 0x01, 0x00, 0x02, 0x01, 0x00, 0x00, 0x01];
/// Sort direction `0000`.
pub const ASCENDING: u16 = 0;
/// Sort direction `0001`.
pub const DESCENDING: u16 = 1;
/// Sort direction `0002`, « Tri selon liste de valeurs » (🔸 deduced from
/// the dialog order). Sorted ascending until value lists exist.
pub const VALUE_LIST: u16 = 2;

const DEF: u8 = 0x02;
const CRITERIA: u8 = 0x03;
const LAST_ID: u8 = 0x00;
const UID: u8 = 0xD8;
const USE_TAG: [u8; 2] = [0x03, 0x21];

/// A criterion's operator (§2.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Op {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    /// `×`: every record.
    All,
    /// A code §2.3 does not list, kept; it matches nothing (chosen).
    Other(u8),
}

impl Op {
    pub const ALL: [Self; 7] = [
        Self::Eq,
        Self::Ne,
        Self::Lt,
        Self::Le,
        Self::Gt,
        Self::Ge,
        Self::All,
    ];

    pub fn code(self) -> u8 {
        match self {
            Self::Other(c) => c,
            o => Self::ALL.iter().position(|&a| a == o).unwrap_or(0) as u8,
        }
    }

    pub fn from_code(c: u8) -> Self {
        Self::ALL
            .get(usize::from(c))
            .copied()
            .unwrap_or(Self::Other(c))
    }

    /// The operator read from the other side, the fields kept in place:
    /// `a > k` read from k's side is `k < a` (V03).
    pub fn reversed(self) -> Self {
        match self {
            Self::Lt => Self::Gt,
            Self::Le => Self::Ge,
            Self::Gt => Self::Lt,
            Self::Ge => Self::Le,
            o => o,
        }
    }

    /// Whether `left op right` holds when left compares `o` to right.
    pub fn holds(self, o: Ordering) -> bool {
        match self {
            Self::Eq => o.is_eq(),
            Self::Ne => o.is_ne(),
            Self::Lt => o.is_lt(),
            Self::Le => o.is_le(),
            Self::Gt => o.is_gt(),
            Self::Ge => o.is_ge(),
            Self::All => true,
            Self::Other(_) => false,
        }
    }
}

/// Criterion `03/<i>`: field of occurrence 1, operator, field of
/// occurrence 2.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Criterion {
    pub op: Op,
    pub field1: u32,
    pub field2: u32,
}

impl Criterion {
    pub fn encode(&self) -> Option<Vec<u8>> {
        Some([vec![self.op.code()], lp(self.field1)?, lp(self.field2)?].concat())
    }

    pub fn parse(v: &[u8]) -> Option<Self> {
        let (&op, r) = v.split_first()?;
        let (field1, r) = take_lp(r)?;
        let (field2, r) = take_lp(r)?;
        r.is_empty().then_some(Self {
            op: Op::from_code(op),
            field1,
            field2,
        })
    }
}

/// One line of the *Tri* dialog (24 bytes with 1-byte field keys).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SortEntry {
    /// The sorted side.
    pub occ: u32,
    pub field: u32,
    /// [`ASCENDING`], [`DESCENDING`], [`VALUE_LIST`] (🔸 sorted
    /// ascending).
    pub direction: u16,
    /// 🔸 Kept as stored; [`SORT_MID`] when new.
    pub mid: [u8; 10],
    /// 🔸 The last 4 bytes, kept; zero when new.
    pub tail: [u8; 4],
}

impl SortEntry {
    pub fn new(occ: u32, field: u32, descending: bool) -> Self {
        Self {
            occ,
            field,
            direction: if descending { DESCENDING } else { ASCENDING },
            mid: SORT_MID,
            tail: [0; 4],
        }
    }

    fn encode(&self, out: &mut Vec<u8>) -> Option<()> {
        out.extend(lp(self.occ)?);
        out.extend(lp(self.field)?);
        out.extend_from_slice(&self.mid);
        out.extend_from_slice(&self.direction.to_be_bytes());
        out.extend_from_slice(&self.tail);
        Some(())
    }

    fn take(b: &[u8]) -> Option<(Self, &[u8])> {
        let (occ, r) = take_lp(b)?;
        let (field, r) = take_lp(r)?;
        let (mid, r) = r.split_first_chunk::<10>()?;
        let (dir, r) = r.split_first_chunk::<2>()?;
        let (tail, r) = r.split_first_chunk::<4>()?;
        Some((
            Self {
                occ,
                field,
                direction: u16::from_be_bytes(*dir),
                mid: *mid,
                tail: *tail,
            },
            r,
        ))
    }
}

/// A relationship as *Modifier le lien* defines it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RelDef {
    /// The left occurrence.
    pub occ1: u32,
    /// The right occurrence.
    pub occ2: u32,
    /// The sort of occurrence 2's records (used with [`SORT_2`]).
    pub sort2: Vec<SortEntry>,
    /// The sort of occurrence 1's records (used with [`SORT_1`]).
    pub sort1: Vec<SortEntry>,
    /// The option flags.
    pub flags: u32,
    /// `03/1`, `03/2`…, combined with AND.
    pub criteria: Vec<Criterion>,
}

impl RelDef {
    /// Occurrences 1 and 2 joined by `criteria`, no sort, no option.
    pub fn new(occ1: u32, occ2: u32, criteria: Vec<Criterion>) -> Self {
        Self {
            occ1,
            occ2,
            criteria,
            ..Self::default()
        }
    }

    /// The definition `02`: occ1, occ2, sort of 2, sort of 1, flags.
    pub fn encode(&self) -> Option<Vec<u8>> {
        let mut out = [lp(self.occ1)?, lp(self.occ2)?].concat();
        for s in [&self.sort2, &self.sort1] {
            out.extend_from_slice(&(s.len() as u32).to_be_bytes());
            for e in s {
                e.encode(&mut out)?;
            }
        }
        out.extend_from_slice(&self.flags.to_be_bytes());
        Some(out)
    }

    /// Reads a definition `02` (criteria empty).
    pub fn parse(v: &[u8]) -> Option<Self> {
        let (occ1, r) = take_lp(v)?;
        let (occ2, mut r) = take_lp(r)?;
        let mut sorts = [Vec::new(), Vec::new()];
        for s in &mut sorts {
            let (n, rest) = r.split_first_chunk::<4>()?;
            r = rest;
            for _ in 0..u32::from_be_bytes(*n) {
                let (e, rest) = SortEntry::take(r)?;
                s.push(e);
                r = rest;
            }
        }
        let flags = u32::from_be_bytes(r.try_into().ok()?);
        let [sort2, sort1] = sorts;
        Some(Self {
            occ1,
            occ2,
            sort2,
            sort1,
            flags,
            criteria: Vec::new(),
        })
    }

    /// The other end, seen from `occ`.
    pub fn other(&self, occ: u32) -> Option<u32> {
        match occ {
            o if o == self.occ1 => Some(self.occ2),
            o if o == self.occ2 => Some(self.occ1),
            _ => None,
        }
    }
}

/// One entry `03/FB/05/<n>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Relationship {
    pub id: u32,
    pub def: RelDef,
    pub uid: Option<Vec<u8>>,
    pub meta: Meta,
}

/// The catalog `03/FB`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RelCatalog {
    /// Header `00`.
    pub last_id: Option<u32>,
    /// Header `04`.
    pub count: u32,
    pub uid: Option<Vec<u8>>,
    pub meta: Meta,
    /// The entries whose `02` and criteria read (others are skipped).
    pub rels: BTreeMap<u32, Relationship>,
}

fn rel_base() -> Vec<Key> {
    vec![vec![RELATIONSHIPS[0]], vec![RELATIONSHIPS[1]]]
}

fn rel_entry(id: u32) -> Option<FullKey> {
    Some(join(&rel_base(), &[&[ENTRIES], &key_number(id)?]))
}

pub(crate) fn rels_of(m: &Items) -> RelCatalog {
    let c = read_cat(m, &rel_base());
    let e = join(&rel_base(), &[&[ENTRIES]]);
    let ids: BTreeSet<u32> = m
        .keys()
        .filter(|k| k.full.len() > e.len() && k.full.starts_with(&e))
        .filter_map(|k| parse_key_number(&k.full[e.len()]))
        .collect();
    let rels = ids
        .into_iter()
        .filter_map(|id| {
            let at = rel_entry(id)?;
            let mut def = RelDef::parse(get(m, join(&at, &[&[DEF]]))?)?;
            let cr = join(&at, &[&[CRITERIA]]);
            let mut crit: Vec<(u32, Criterion)> = Vec::new();
            for (k, v) in m.iter().filter(|(k, _)| {
                k.kind == ItemKind::Value && k.full.len() == cr.len() + 1 && k.full.starts_with(&cr)
            }) {
                crit.push((parse_key_number(&k.full[cr.len()])?, Criterion::parse(v)?));
            }
            crit.sort_by_key(|c| c.0);
            def.criteria = crit.into_iter().map(|c| c.1).collect();
            Some((
                id,
                Relationship {
                    id,
                    def,
                    uid: get(m, join(&at, &[&[UID]])).cloned(),
                    meta: read_meta(m, &at),
                },
            ))
        })
        .collect();
    RelCatalog {
        last_id: c.last_id,
        count: c.count,
        uid: c.uid,
        meta: c.meta,
        rels,
    }
}

/// The relationship catalog of `file`.
pub fn read_relationships(file: &[u8]) -> Result<RelCatalog, FileError> {
    Ok(rels_of(&items(file)?))
}

/// Checks `def` against the occurrences and the other relationships
/// (all but `except`).
fn validate(m: &Items, def: &RelDef, except: Option<u32>) -> Result<(), GraphError> {
    let occs = occs_of(m);
    for o in [def.occ1, def.occ2] {
        if !occs.contains_key(&o) {
            return Err(GraphError::NoOccurrence(o));
        }
    }
    if def.occ1 == def.occ2 {
        return Err(GraphError::SameOccurrence);
    }
    if def.criteria.is_empty() {
        return Err(GraphError::NoCriteria);
    }
    if def.sort1.iter().any(|s| s.occ != def.occ1) || def.sort2.iter().any(|s| s.occ != def.occ2) {
        return Err(GraphError::BadSort);
    }
    let rels = rels_of(m).rels;
    let adj = adjacency(rels.values().filter(|r| Some(r.id) != except));
    if routes_from(&adj, def.occ1).contains_key(&def.occ2) {
        return Err(GraphError::Cycle(def.occ1, def.occ2));
    }
    Ok(())
}

/// Writes `02` and the criteria of relationship `id` (replacing them).
fn write_def(m: &mut Items, id: u32, def: &RelDef) -> Result<FullKey, GraphError> {
    let e = rel_entry(id).ok_or(TableError::NoId)?;
    marker(m, &e);
    m.insert(
        ItemKey::value(join(&e, &[&[DEF]])),
        def.encode().ok_or(TableError::NoId)?,
    );
    let cr = join(&e, &[&[CRITERIA]]);
    remove_under(m, &cr);
    marker(m, &cr);
    for (i, c) in (1u32..).zip(&def.criteria) {
        let k = key_number(i).ok_or(TableError::NoId)?;
        m.insert(
            ItemKey::value(join(&cr, &[&k])),
            c.encode().ok_or(TableError::NoId)?,
        );
    }
    Ok(e)
}

/// Creates a relationship (§2.6): id = header `00` + 1 (never reused),
/// `00` and `04` updated, the entry with `02`, `03/<i>`, a new `D8` and
/// `FC…`, the header touched, then [`sync`].
pub fn create_relationship(
    file: &mut Vec<u8>,
    def: &RelDef,
    who: Author<'_>,
    layout: Layout,
) -> Result<u32, GraphError> {
    let before = items(file)?;
    let mut m = before.clone();
    validate(&m, def, None)?;
    let c = rels_of(&m);
    let id = c
        .last_id
        .into_iter()
        .chain(c.rels.keys().copied())
        .max()
        .map_or(Some(1), |n| n.checked_add(1))
        .ok_or(TableError::NoId)?;
    let h = join(&rel_base(), &[&[HEADER]]);
    marker(&mut m, &h);
    m.insert(
        ItemKey::value(join(&h, &[&[LAST_ID]])),
        id_value(id).ok_or(TableError::NoId)?,
    );
    m.insert(
        ItemKey::value(join(&h, &[&[COUNT]])),
        (c.count + 1).to_be_bytes().to_vec(),
    );
    if c.uid.is_none() {
        m.insert(ItemKey::value(join(&h, &[&[UID]])), new_uid());
    }
    touch(&mut m, &h, who)?;
    let e = write_def(&mut m, id, def)?;
    m.insert(ItemKey::value(join(&e, &[&[UID]])), new_uid());
    touch(&mut m, &e, who)?;
    sync(&mut m, who)?;
    commit(file, &before, &m, layout)?;
    Ok(id)
}

/// Replaces relationship `id`'s definition and criteria (operator,
/// criteria, options, sorts, even its occurrences); the entry is touched
/// (chosen: not the header), then [`sync`]. Changing only an operator
/// rewrites only that criterion's first byte (and `FC…`).
pub fn update_relationship(
    file: &mut Vec<u8>,
    id: u32,
    def: &RelDef,
    who: Author<'_>,
    layout: Layout,
) -> Result<(), GraphError> {
    let before = items(file)?;
    let mut m = before.clone();
    if !rels_of(&m).rels.contains_key(&id) {
        return Err(GraphError::NoRelationship(id));
    }
    validate(&m, def, Some(id))?;
    let e = write_def(&mut m, id, def)?;
    touch(&mut m, &e, who)?;
    sync(&mut m, who)?;
    commit(file, &before, &m, layout)?;
    Ok(())
}

/// Removes entry `id`, `04` − 1, `00` kept, header touched; no [`sync`].
pub(crate) fn remove_rel(m: &mut Items, id: u32, who: Author<'_>) -> Result<(), GraphError> {
    let c = rels_of(m);
    remove_under(m, &rel_entry(id).ok_or(TableError::NoId)?);
    let h = join(&rel_base(), &[&[HEADER]]);
    m.insert(
        ItemKey::value(join(&h, &[&[COUNT]])),
        c.count.saturating_sub(1).to_be_bytes().to_vec(),
    );
    touch(m, &h, who)?;
    Ok(())
}

/// Deletes relationship `id` (§2.6): the entry, `04` − 1, `00` unchanged,
/// and what it created in the derived structures ([`sync`]).
pub fn delete_relationship(
    file: &mut Vec<u8>,
    id: u32,
    who: Author<'_>,
    layout: Layout,
) -> Result<(), GraphError> {
    let before = items(file)?;
    let mut m = before.clone();
    if !rels_of(&m).rels.contains_key(&id) {
        return Err(GraphError::NoRelationship(id));
    }
    remove_rel(&mut m, id, who)?;
    sync(&mut m, who)?;
    commit(file, &before, &m, layout)?;
    Ok(())
}

/// The name the « Ajouter un lien » dialog proposes for a new occurrence
/// of `occ` (§2.4, V08): its name, a space and the first free number from
/// 2 (`Cc` → `Cc 2`). 🔸 Only `2` was observed; names compare ignoring case.
pub fn proposed_occurrence_name(file: &[u8], occ: u32) -> Result<String, GraphError> {
    let occs = occs_of(&items(file)?);
    let base = &occs.get(&occ).ok_or(GraphError::NoOccurrence(occ))?.name;
    let taken = |n: &str| {
        occs.values()
            .any(|o| o.name.to_lowercase() == n.to_lowercase())
    };
    Ok((2u32..)
        .map(|i| format!("{base} {i}"))
        .find(|n| !taken(n))
        .unwrap_or_default())
}

/// The dialog's *OK* after [`GraphError::Cycle`]: adds an occurrence of
/// `def.occ2`'s table named by [`proposed_occurrence_name`] and creates
/// the relationship to it instead (sort 2 moved to it). Returns (new
/// occurrence, relationship); the file is unchanged on error. 🔸 The new
/// box gets the default place.
pub fn link_via_new_occurrence(
    file: &mut Vec<u8>,
    def: &RelDef,
    who: Author<'_>,
    layout: Layout,
) -> Result<(u32, u32), GraphError> {
    let occs = occs_of(&items(file)?);
    let od = occs
        .get(&def.occ2)
        .and_then(|o| o.def)
        .ok_or(GraphError::NoOccurrence(def.occ2))?;
    let name = proposed_occurrence_name(file, def.occ2)?;
    let mut work = file.clone();
    let occ = create_occurrence(
        &mut work,
        &name,
        &OccDef::new(od.source, od.table),
        who,
        layout,
    )?;
    let mut d = def.clone();
    d.occ2 = occ;
    for s in &mut d.sort2 {
        s.occ = occ;
    }
    let id = create_relationship(&mut work, &d, who, layout)?;
    *file = work;
    Ok((occ, id))
}

type Adjacency = BTreeMap<u32, Vec<(u32, u32)>>;

fn adjacency<'a>(rels: impl Iterator<Item = &'a Relationship>) -> Adjacency {
    let mut adj = Adjacency::new();
    for r in rels {
        adj.entry(r.def.occ1).or_default().push((r.def.occ2, r.id));
        adj.entry(r.def.occ2).or_default().push((r.def.occ1, r.id));
    }
    adj
}

/// Every occurrence reachable from `from`, with the first relationship on
/// the (breadth-first) path.
fn routes_from(adj: &Adjacency, from: u32) -> BTreeMap<u32, u32> {
    let mut out = BTreeMap::new();
    let mut queue: VecDeque<(u32, Option<u32>)> = VecDeque::from([(from, None)]);
    while let Some((o, first)) = queue.pop_front() {
        for &(next, rel) in adj.get(&o).into_iter().flatten() {
            if next != from && !out.contains_key(&next) {
                let f = first.unwrap_or(rel);
                out.insert(next, f);
                queue.push_back((next, Some(f)));
            }
        }
    }
    out
}

/// The route table §2.2 implies for `rels`: from → to → first relationship.
pub fn routes(rels: &RelCatalog) -> BTreeMap<u32, BTreeMap<u32, u32>> {
    let adj = adjacency(rels.rels.values());
    adj.keys()
        .map(|&o| (o, routes_from(&adj, o)))
        .filter(|(_, r)| !r.is_empty())
        .collect()
}

/// The field uses §2.2 implies: (table, field, through, toward), for local
/// occurrences of existing tables.
pub(crate) fn uses_of(m: &Items) -> BTreeSet<(u32, u32, u32, u32)> {
    let occs = occs_of(m);
    let tables = read_cat(m, &[vec![TABLES[0]], vec![TABLES[1]]]).entries;
    let table = |o: u32| {
        occs.get(&o)
            .and_then(|o| o.def)
            .filter(|d| d.source == 0 && tables.contains_key(&d.table))
            .map(|d| d.table)
    };
    let mut out = BTreeSet::new();
    for r in rels_of(m).rels.values() {
        let d = &r.def;
        let sides = [
            (
                d.occ1,
                d.occ2,
                d.criteria.iter().map(|c| c.field1).collect::<Vec<_>>(),
                &d.sort1,
            ),
            (
                d.occ2,
                d.occ1,
                d.criteria.iter().map(|c| c.field2).collect(),
                &d.sort2,
            ),
        ];
        for (o, other, fields, sort) in sides {
            if let Some(t) = table(o) {
                for f in fields.into_iter().chain(sort.iter().map(|s| s.field)) {
                    out.insert((t, f, o, other));
                }
            }
        }
    }
    out
}

/// Removes the marker at `at` and its parents down to length `stop` while
/// nothing else is under them.
///
/// ponytail: a full scan per level; a range query when the tree is large.
fn prune(m: &mut Items, mut at: FullKey, stop: usize) {
    while at.len() > stop {
        if m.keys()
            .any(|k| k.full.len() > at.len() && k.full.starts_with(&at))
        {
            return;
        }
        m.remove(&ItemKey::marker(at.clone()));
        at.pop();
    }
}

/// Makes the route table, every occurrence's `FB` and the `0E` use nodes
/// agree with the relationships in `m` (module notes).
pub fn sync(m: &mut Items, who: Author<'_>) -> Result<(), GraphError> {
    let rels = rels_of(m);
    let occs = occs_of(m);
    let h = occ_header();
    let key = |n: u32| key_number(n).ok_or(TableError::NoId);
    let idv = |n: u32| id_value(n).ok_or(TableError::NoId);

    // The route table.
    let r08 = join(&h, &[&[ROUTES]]);
    remove_under(m, &r08);
    let routes = routes(&rels);
    if !routes.is_empty() {
        marker(m, &r08);
    }
    for (from, tos) in &routes {
        let at = join(&r08, &[&key(*from)?]);
        marker(m, &at);
        for (to, rel) in tos {
            m.insert(ItemKey::value(join(&at, &[&key(*to)?])), idv(*rel)?);
        }
    }

    // `FB` of each occurrence.
    let adj = adjacency(rels.rels.values());
    for &o in occs.keys() {
        let e = occ_entry(o).ok_or(TableError::NoId)?;
        let fb = join(&e, &[&[FB]]);
        let old: Vec<(ItemKey, Vec<u8>)> = m
            .iter()
            .filter(|(k, _)| k.full.starts_with(&fb))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        remove_under(m, &fb);
        let mut new = Vec::new();
        if let Some(links) = adj.get(&o) {
            new.push((ItemKey::marker(fb.clone()), vec![]));
            for &(other, rel) in links {
                new.push((ItemKey::value(join(&fb, &[&key(other)?])), idv(rel)?));
            }
        }
        new.sort();
        m.extend(new.iter().cloned());
        if old != new {
            touch(m, &e, who)?;
        }
    }

    // The `0E` use nodes.
    let base = join(&h, &[&[USES]]);
    let want = uses_of(m);
    let fields_wanted: BTreeSet<(u32, u32)> = want.iter().map(|u| (u.0, u.1)).collect();
    let mut have = BTreeSet::new();
    let mut fields_have = BTreeSet::new();
    for (k, v) in m.iter() {
        let s = &k.full;
        if !s.starts_with(&base) {
            continue;
        }
        let r = &s[base.len()..];
        let n = |i: usize| parse_key_number(&r[i]);
        match (k.kind, r.len()) {
            (ItemKind::Marker, 5) if r[1] == [0] => {
                if let (Some(t), Some(f), Some(o), Some(x)) = (n(0), n(2), n(3), n(4)) {
                    have.insert((t, f, o, x));
                }
            }
            (ItemKind::Value, 3) if r[1] != [0] && r[2] == [0] && v.starts_with(&USE_TAG) => {
                if let (Some(t), Some(f)) = (n(0), n(1)) {
                    fields_have.insert((t, f));
                }
            }
            _ => {}
        }
    }
    for &(t, f, o, x) in have.difference(&want) {
        let at = join(&base, &[&key(t)?, &[0], &key(f)?, &key(o)?, &key(x)?]);
        m.remove(&ItemKey::marker(at.clone()));
        prune(m, at, base.len() + 1);
    }
    for &(t, f) in fields_have.difference(&fields_wanted) {
        let at = join(&base, &[&key(t)?, &key(f)?]);
        m.remove(&ItemKey::value(join(&at, &[&[0]])));
        prune(m, at, base.len() + 1);
    }
    for &(t, f) in fields_wanted.difference(&fields_have) {
        let at = join(&base, &[&key(t)?, &key(f)?]);
        marker(m, &base);
        marker(m, &at[..at.len() - 1]);
        marker(m, &at);
        let v = [&USE_TAG[..], &lp(f).ok_or(TableError::NoId)?].concat();
        m.insert(ItemKey::value(join(&at, &[&[0]])), v);
    }
    for &(t, f, o, x) in want.difference(&have) {
        let segs = [key(t)?, vec![0], key(f)?, key(o)?, key(x)?];
        for i in 1..=segs.len() {
            let at: FullKey = base
                .iter()
                .cloned()
                .chain(segs[..i].iter().cloned())
                .collect();
            marker(m, &at);
        }
    }
    Ok(())
}

/// What resolution needs of an occurrence's base table: its field types
/// and its records in creation order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TableData {
    /// Field types (a calculation by its result type); a field absent here
    /// compares as text.
    pub types: BTreeMap<u16, DataType>,
    /// Record id and contents, in creation (id) order.
    pub records: Vec<(u32, Record)>,
}

/// [`TableData`] of local table `table`, read from `file`.
pub fn table_data(file: &[u8], table: u32) -> Result<TableData, GraphError> {
    let ids = record_ids(file, table)?;
    let m = items(file)?;
    let key = key_number(table).ok_or(GraphError::NoTable(table))?;
    let types = read_fc(&m, &key)
        .fields
        .iter()
        .filter_map(|(&id, f)| Some((u16::try_from(id).ok()?, f.definition?.data_type()?)))
        .collect();
    let records = ids
        .into_iter()
        .filter_map(|id| Some((id, record_of(&m, &record_path(table, id)?))))
        .collect();
    Ok(TableData { types, records })
}

/// Repetition 1 of field `f`, `None` when empty (🔸 other repetitions
/// are not match values here).
fn value(r: &Record, f: u32) -> Option<&str> {
    let f = u16::try_from(f).ok()?;
    r.fields
        .get(&f)?
        .get(&1)
        .map(String::as_str)
        .filter(|s| !s.is_empty())
}

/// The match keys of field `f`: each non-empty line, cut at the CAL-10b
/// §2.1 separators (CR, LF, U+2028, U+2029); §2.4 v1.1.
fn lines(r: &Record, f: u32) -> Vec<&str> {
    value(r, f).map_or_else(Vec::new, |v| {
        v.split(['\r', '\n', '\u{2028}', '\u{2029}'])
            .filter(|l| !l.is_empty())
            .collect()
    })
}

/// The type two fields compare as: theirs when they agree, else text
/// (chosen; §2.4 only observed pairs of one type).
fn common(t1: Option<&DataType>, t2: Option<&DataType>) -> DataType {
    match (t1, t2) {
        (Some(a), Some(b)) if a == b => *a,
        _ => DataType::Text,
    }
}

fn type_of(t: &TableData, f: u32) -> Option<&DataType> {
    t.types.get(&u16::try_from(f).ok()?)
}

/// A value read as its field's type.
enum Typed<'a> {
    Num(Number),
    /// Date serial, or time / timestamp microseconds (CAL-15).
    Int(i128),
    Text(&'a str),
}

/// The current calendar year, for two-digit years in dates (CAL-15).
fn current_year() -> i32 {
    let days = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() / 86_400);
    let serial = cal15::cal::serial(1970, 1, 1) + i64::try_from(days).unwrap_or(0);
    i32::try_from(cal15::cal::ymd(serial).0).unwrap_or(2026)
}

/// `s` as type `ty` in the file's locale: Number by CAL-02, Date, Time and
/// Timestamp by CAL-15 (🔸 Time and Timestamp follow the Date rule, not
/// observed), the others as text. `None` when it does not convert.
fn typed<'a>(s: &'a str, ty: DataType, l: &Locale) -> Option<Typed<'a>> {
    let ctx = cal15::Ctx {
        locale: if l.month_first {
            cal15::Locale::EnUs
        } else {
            cal15::Locale::FrFr
        },
        current_year: current_year(),
    };
    Some(match ty {
        DataType::Number => Typed::Num(text_to_number(s, l).ok().flatten()?),
        DataType::Date => Typed::Int(cal15::text::parse_date(s, &ctx)?.0.into()),
        DataType::Time => Typed::Int(cal15::text::parse_time(s, &ctx)?.0),
        DataType::Timestamp => Typed::Int(cal15::text::parse_timestamp(s, &ctx)?),
        _ => Typed::Text(s),
    })
}

fn compare_typed(a: &Typed<'_>, b: &Typed<'_>) -> Ordering {
    match (a, b) {
        (Typed::Num(x), Typed::Num(y)) => x.compare(y),
        (Typed::Int(x), Typed::Int(y)) => x.cmp(y),
        (Typed::Text(x), Typed::Text(y)) => compare_text(x, y),
        _ => Ordering::Equal,
    }
}

/// Compares `a` and `b` as type `ty` (§2.4: by type, dates as dates, V01);
/// text by [`compare_text`]. `None` when one does not convert.
fn compare(a: &str, b: &str, ty: DataType, locale: &Locale) -> Option<Ordering> {
    Some(compare_typed(
        &typed(a, ty, locale)?,
        &typed(b, ty, locale)?,
    ))
}

/// One criterion seen from the source side.
struct Oriented {
    op: Op,
    src: u32,
    dst: u32,
}

/// Every criterion holds (AND). Multi-line keys: a criterion holds when
/// any line of one side and any line of the other satisfy it (V04, V05;
/// 🔸 with the order operators).
fn matches(
    cs: &[Oriented],
    s: &Record,
    s_t: &TableData,
    d: &Record,
    d_t: &TableData,
    locale: &Locale,
) -> bool {
    cs.iter().all(|c| {
        if c.op == Op::All {
            return true;
        }
        let ty = common(type_of(s_t, c.src), type_of(d_t, c.dst));
        let theirs = lines(d, c.dst);
        lines(s, c.src).iter().any(|a| {
            theirs
                .iter()
                .any(|b| compare(a, b, ty, locale).is_some_and(|o| c.op.holds(o)))
        })
    })
}

/// Sorts `recs` (stable) by `sort`, each value as its field's type. An
/// empty value comes first ascending, last descending (V06); 🔸 a value
/// that does not convert sorts as empty.
fn sort_records(recs: &mut [&(u32, Record)], sort: &[SortEntry], t: &TableData, l: &Locale) {
    recs.sort_by(|x, y| {
        for s in sort {
            let ty = type_of(t, s.field).copied().unwrap_or(DataType::Text);
            let key = |r| value(r, s.field).and_then(|v| typed(v, ty, l));
            let o = match (key(&x.1), key(&y.1)) {
                (None, None) => Ordering::Equal,
                (None, Some(_)) => Ordering::Less,
                (Some(_), None) => Ordering::Greater,
                (Some(a), Some(b)) => compare_typed(&a, &b),
            };
            let o = if s.direction == DESCENDING {
                o.reverse()
            } else {
                o
            };
            if o.is_ne() {
                return o;
            }
        }
        Ordering::Equal
    });
}

/// The records of `rel`'s other end related to any of `sources` (records
/// of `from`), §2.4: every criterion holds (AND), an empty match field
/// matches nothing, `×` matches every record, values compare by type
/// (numbers, dates, times), multi-line keys line by line; in creation
/// order, then the side's sort when its flag is set (stable). The result is
/// the union over `sources`, in the order of the other end, each record
/// once (V07).
/// `None` when `from` is not an end of `rel` or `data` lacks an end.
pub fn related_to_any(
    rel: &RelDef,
    from: u32,
    sources: &[&Record],
    data: &BTreeMap<u32, &TableData>,
    locale: &Locale,
) -> Option<Vec<u32>> {
    let to = rel.other(from)?;
    let (src, dst) = (data.get(&from)?, data.get(&to)?);
    let forward = from == rel.occ1;
    let cs: Vec<Oriented> = rel
        .criteria
        .iter()
        .map(|c| match forward {
            true => Oriented {
                op: c.op,
                src: c.field1,
                dst: c.field2,
            },
            false => Oriented {
                op: c.op.reversed(),
                src: c.field2,
                dst: c.field1,
            },
        })
        .collect();
    let mut out: Vec<&(u32, Record)> = dst
        .records
        .iter()
        .filter(|(_, d)| sources.iter().any(|s| matches(&cs, s, src, d, dst, locale)))
        .collect();
    let (flag, sort) = match forward {
        true => (SORT_2, &rel.sort2),
        false => (SORT_1, &rel.sort1),
    };
    if rel.flags & flag != 0 {
        sort_records(&mut out, sort, dst, locale);
    }
    Some(out.into_iter().map(|r| r.0).collect())
}

/// The related records of `source` (a record of `from`) through `rel`;
/// the first one is the "first related record" (`rel::v`).
pub fn related(
    rel: &RelDef,
    from: u32,
    source: &Record,
    data: &BTreeMap<u32, &TableData>,
    locale: &Locale,
) -> Option<Vec<u32>> {
    related_to_any(rel, from, &[source], data, locale)
}

/// Follows `path` from `source` (a record of `from`): each hop takes the
/// union of the records related to every record of the previous hop, in
/// the order of the hop's end (its creation order or sort), each once
/// (§2.4 A → B → C, V07). 🔸 A sorted end and duplicates were not observed. `None` when the path is
/// not connected or `data` lacks an occurrence.
pub fn resolve(
    path: &[&RelDef],
    from: u32,
    source: &Record,
    data: &BTreeMap<u32, &TableData>,
    locale: &Locale,
) -> Option<Vec<u32>> {
    let mut occ = from;
    let mut current: Vec<&Record> = vec![source];
    let mut ids = Vec::new();
    for rel in path {
        let next = rel.other(occ)?;
        ids = related_to_any(rel, occ, &current, data, locale)?;
        let recs = &data.get(&next)?.records;
        current = ids
            .iter()
            .filter_map(|id| recs.iter().find(|r| r.0 == *id).map(|r| &r.1))
            .collect();
        occ = next;
    }
    Some(ids)
}

/// The records of `rel`'s other end that deleting `source` (a record of
/// `from`) deletes (§2.4): **all** its related records when the other end
/// has the delete option ([`DELETE_2`] from occurrence 1, [`DELETE_1`]
/// from occurrence 2), even those still related to other records; else
/// none.
pub fn cascade(
    rel: &RelDef,
    from: u32,
    source: &Record,
    data: &BTreeMap<u32, &TableData>,
    locale: &Locale,
) -> Vec<u32> {
    let flag = if from == rel.occ1 { DELETE_2 } else { DELETE_1 };
    if rel.flags & flag == 0 {
        return Vec::new();
    }
    related(rel, from, source, data, locale).unwrap_or_default()
}

/// Deletes record `id` of occurrence `occ`'s base table and, through
/// [`cascade`], the related records of every relationship with the delete
/// option, then theirs: cascades chain (V09), each record visited once.
/// A deleted record follows the relationships of **every** occurrence of
/// its table, not only the one it was reached through (v1.2, V10).
/// Returns the (table, record) pairs deleted, in order. External
/// occurrences are not followed.
pub fn delete_record_cascade(
    file: &mut Vec<u8>,
    occ: u32,
    id: u32,
    locale: &Locale,
    layout: Layout,
) -> Result<Vec<(u32, u32)>, GraphError> {
    let occs = read_occurrences_local(file)?;
    let rels = read_relationships(file)?;
    let t0 = *occs.get(&occ).ok_or(GraphError::NoOccurrence(occ))?;
    let mut done: Vec<(u32, u32)> = Vec::new();
    let mut queue = VecDeque::from([(t0, id)]);
    while let Some((t, r)) = queue.pop_front() {
        if done.contains(&(t, r)) {
            continue;
        }
        let data_t = table_data(file, t)?;
        let Some((_, rec)) = data_t.records.iter().find(|x| x.0 == r) else {
            continue;
        };
        for o in occs.iter().filter(|x| *x.1 == t).map(|x| *x.0) {
            for rel in rels.rels.values().map(|x| &x.def) {
                let Some(other) = rel.other(o) else { continue };
                let Some(&t2) = occs.get(&other) else {
                    continue;
                };
                let data_x = table_data(file, t2)?;
                let data = BTreeMap::from([(o, &data_t), (other, &data_x)]);
                for x in cascade(rel, o, rec, &data, locale) {
                    queue.push_back((t2, x));
                }
            }
        }
        delete_record(file, t, r, layout)?;
        done.push((t, r));
    }
    Ok(done)
}

/// Local occurrence → base table.
fn read_occurrences_local(file: &[u8]) -> Result<BTreeMap<u32, u32>, FileError> {
    Ok(occs_of(&items(file)?)
        .into_values()
        .filter_map(|o| Some((o.id, o.def.filter(|d| d.source == 0)?.table)))
        .collect())
}
