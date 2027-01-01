//! FND-08 v1.1: saved finds and recent finds, node `02/5d/10`.
//!
//! - [`read_finds`]: the entries `06/<id>` (`06` key `00` = `01` + the
//!   request count, `06/<n>` one key per criterion `00` + occurrence
//!   [`id_value`] + field [`id_value`] → text XOR-5A, `05` key `00` the
//!   found count on 4 bytes), `06` key `00` the last id, the recent order
//!   `01` (keys `01`…`18`, `02` + id, oldest first) and the names `03`
//!   (id → name XOR-5A).
//! - [`record_find`] (§2.2: a find identical to a listed one moves it to
//!   the top, else a new entry; the order is capped at [`KEEP`]),
//!   [`run_saved_find`] (the same entry moves, it is not copied) and
//!   [`save_find`] (*Enregistrer la recherche active…*);
//!   [`update_saved_find`] (v1.1, the request editor of §2.3.1).
//! - [`menu`]: the menu *Recherches enregistrées* (§2.1) with a
//!   [`FindSession`]: *Effacer toutes les recherches récentes* hides the
//!   listed entries for the session only, the file is not changed.
//! - [`label`], [`summary`], [`manager`]: the labels and the two dialogs
//!   of §2.3.
//!
//! Choices, each 🔸 or silent in the spec:
//! - an omit request is stored as an empty key `00` in its request node,
//!   as in a step's stored requests (SCR-15 §2.3); the labels do not mark
//!   it;
//! - the first id of a file without entries is 128 (`80 00`);
//! - an entry pushed out of the 24 is removed unless it has a name;
//! - a find typed again matches only an unnamed listed entry; saving the
//!   active find makes a new named entry, not in the recent order until it
//!   is run;
//! - re-running a find rewrites its found count;
//! - the request node key `FC` = `01 01` is written on new entries, an
//!   existing one is kept;
//! - within a request, the manager's summary joins criteria with ` ET `;
//! - saved finds are listed in the menu by creation order.

use std::collections::{BTreeMap, BTreeSet};

use crate::scripts::{FieldRef, StoredRequest};
use crate::stream::{FileError, FullKey, Key};
use crate::tables::{
    Items, collation_key, commit, get, id_value, items_under, join, key_number, marker,
    parse_id_value, parse_key_number,
};
use crate::text::{decode_text, encode_text};
use crate::tree::{ItemKey, ItemKind};
use crate::update::{Layout, UpdateError};

/// Entries kept in the recent order (§2.4).
pub const KEEP: usize = 24;
/// Recent finds shown in the menu (§2.1).
pub const SHOWN: usize = 10;
/// Perform Find (§2.5).
pub const PERFORM_FIND: u16 = 28;
/// Open Edit Saved Finds (§2.5).
pub const OPEN_EDIT_SAVED_FINDS: u16 = 149;
/// The manager's title.
pub const MANAGER_TITLE: &str = "Modifier les recherches enregistrées";
/// The save dialog's title.
pub const SAVE_TITLE: &str = "Spécifier les options de la recherche enregistrée";
/// The menu item that empties the recent list (session only).
pub const CLEAR_RECENT: &str = "Effacer toutes les recherches récentes";

const ENTRIES: u8 = 0x06;
const REQUESTS: u8 = 0x06;
const FOUND: u8 = 0x05;
const ORDER: u8 = 0x01;
const NAMES: u8 = 0x03;
const FC: u8 = 0xFC;

/// `02/5d/10`.
pub fn base() -> Vec<Key> {
    vec![vec![0x02], vec![0x5D], vec![0x10]]
}

fn at(rest: &[&[u8]]) -> FullKey {
    join(&base(), rest)
}

fn entry(id: u32) -> FullKey {
    at(&[&[ENTRIES], &key_number(id).unwrap_or_default()])
}

/// One find entry `06/<id>`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Find {
    pub id: u32,
    pub requests: Vec<StoredRequest>,
    /// `05` key `00`; `None` for older entries (key `01` empty, 🔸).
    pub found: Option<u32>,
    /// `03/<id>`: a saved find.
    pub name: Option<String>,
}

/// The whole node `02/5d/10`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Finds {
    /// `06` key `00`.
    pub last_id: Option<u32>,
    pub finds: BTreeMap<u32, Find>,
    /// `01`: ids, oldest first.
    pub recent: Vec<u32>,
}

impl Finds {
    /// The saved finds, by creation order.
    pub fn saved(&self) -> impl Iterator<Item = &Find> {
        self.finds.values().filter(|f| f.name.is_some())
    }
}

/// The criterion key: `00` + occurrence + field, each an [`id_value`].
pub fn criterion_key(f: FieldRef) -> Key {
    let mut k = vec![0];
    k.extend(id_value(f.occurrence).unwrap_or_default());
    k.extend(id_value(f.field).unwrap_or_default());
    k
}

/// The field of a [`criterion_key`].
pub fn parse_criterion_key(k: &[u8]) -> Option<FieldRef> {
    let split = |b: &[u8]| -> Option<(u32, usize)> {
        let n = usize::from(*b.first()?);
        Some((parse_id_value(b.get(..=n)?)?, n + 1))
    };
    let rest = k.strip_prefix(&[0])?;
    let (occurrence, n) = split(rest)?;
    let (field, m) = split(&rest[n..])?;
    (n + m == rest.len()).then_some(FieldRef { occurrence, field })
}

/// Reads node `02/5d/10` of `file`.
pub fn read_finds(file: &[u8]) -> Result<Finds, FileError> {
    Ok(finds_of(&node(file)?))
}

/// The values exactly `depth` keys below `p`.
fn under<'a>(
    m: &'a Items,
    p: &'a [Key],
    depth: usize,
) -> impl Iterator<Item = (&'a ItemKey, &'a Vec<u8>)> + 'a {
    m.iter()
        .filter(move |(k, _)| k.kind == ItemKind::Value)
        .filter(move |(k, _)| k.full.len() == p.len() + depth && k.full.starts_with(p))
}

/// Node `02/5d/10` of `file`, for [`finds_of`], [`save_in`],
/// [`update_in`] and [`delete_in`]; [`write_changes`] puts them back.
pub fn node(file: &[u8]) -> Result<Items, FileError> {
    items_under(file, &base())
}

/// The manager's *OK*: what changed from `was` to `now` changes in `file`,
/// whose other finds, those made meanwhile too, stay.
/// ponytail: two finds added at once on both sides get the same id, and the
/// manager's wins; give it a new one if that is ever seen.
pub fn write_changes(
    file: &mut Vec<u8>,
    was: &Items,
    now: &Items,
    layout: Layout,
) -> Result<(), UpdateError> {
    edit(file, layout, |m| {
        m.retain(|k, _| now.contains_key(k) || !was.contains_key(k));
        let new = now.iter().filter(|(k, v)| was.get(*k) != Some(*v));
        m.extend(new.map(|(k, v)| (k.clone(), v.clone())));
    })
}

/// The finds of a [`node`].
pub fn finds_of(m: &Items) -> Finds {
    let mut out = Finds {
        last_id: get(m, at(&[&[ENTRIES], &[0]])).and_then(|v| parse_id_value(v)),
        ..Finds::default()
    };
    let e = at(&[&[ENTRIES]]);
    let ids: BTreeSet<u32> = m
        .keys()
        .filter(|k| k.full.starts_with(&e))
        // `06` key `00` (the last id) is a value, not an entry.
        .filter(|k| k.full.len() > e.len() + usize::from(k.kind == ItemKind::Value))
        .filter_map(|k| parse_key_number(&k.full[e.len()]))
        .collect();
    for id in ids {
        let at_e = entry(id);
        let rq = join(&at_e, &[&[REQUESTS]]);
        let mut reqs: BTreeMap<u32, StoredRequest> = BTreeMap::new();
        for (k, v) in under(m, &rq, 2) {
            let Some(n) = parse_key_number(&k.full[rq.len()]) else {
                continue;
            };
            let r = reqs.entry(n).or_default();
            let key = &k.full[rq.len() + 1];
            if key == &[0] {
                r.omit = true;
            } else if let Some(f) = parse_criterion_key(key) {
                r.criteria.push((f, decode_text(v).unwrap_or_default()));
            }
        }
        let found = get(m, join(&at_e, &[&[FOUND], &[0]]))
            .and_then(|v| Some(u32::from_be_bytes(v.as_slice().try_into().ok()?)));
        let name = get(m, at(&[&[NAMES], &key_number(id).unwrap_or_default()]))
            .and_then(|v| decode_text(v).ok());
        out.finds.insert(
            id,
            Find {
                id,
                requests: reqs.into_values().collect(),
                found,
                name,
            },
        );
    }
    let o = at(&[&[ORDER]]);
    let mut order: Vec<(u32, u32)> = under(m, &o, 1)
        .filter_map(|(k, v)| Some((parse_key_number(&k.full[o.len()])?, parse_id_value(v)?)))
        .collect();
    order.sort();
    out.recent = order.into_iter().map(|(_, id)| id).collect();
    out
}

/// Marks every node from `02` down to `p`.
fn markers(m: &mut Items, p: &[Key]) {
    for n in 1..=p.len() {
        marker(m, &p[..n]);
    }
}

fn put(m: &mut Items, full: FullKey, v: Vec<u8>) {
    markers(m, &full[..full.len() - 1]);
    m.insert(ItemKey::value(full), v);
}

/// The requests as stored: empty criteria dropped, then requests left
/// without criteria (FND-01 ignores them).
pub fn normalize(requests: &[StoredRequest]) -> Vec<StoredRequest> {
    requests
        .iter()
        .map(|r| StoredRequest {
            omit: r.omit,
            criteria: r
                .criteria
                .iter()
                .filter(|(_, t)| !t.is_empty())
                .cloned()
                .collect(),
        })
        .filter(|r| !r.criteria.is_empty())
        .collect()
}

/// Writes a new entry; returns its id.
fn add_entry(m: &mut Items, requests: &[StoredRequest], found: u32) -> u32 {
    let id = finds_of(m).last_id.map_or(128, |l| l + 1);
    put(m, at(&[&[ENTRIES], &[0]]), id_value(id).unwrap_or_default());
    write_requests(m, id, requests);
    set_found(m, id, found);
    id
}

/// Writes the requests node `06/<id>/06`, replacing what was there.
fn write_requests(m: &mut Items, id: u32, requests: &[StoredRequest]) {
    let rq = join(&entry(id), &[&[REQUESTS]]);
    crate::tables::remove_under(m, &rq);
    put(
        m,
        join(&rq, &[&[0]]),
        id_value(requests.len() as u32).unwrap_or_default(),
    );
    for (i, r) in requests.iter().enumerate() {
        let n = join(&rq, &[&key_number(i as u32 + 1).unwrap_or_default()]);
        markers(m, &n);
        if r.omit {
            put(m, join(&n, &[&[0]]), vec![]);
        }
        for (f, text) in &r.criteria {
            put(m, join(&n, &[&criterion_key(*f)]), encode_text(text));
        }
        put(m, join(&n, &[&[FC]]), vec![1, 1]);
    }
}

fn set_found(m: &mut Items, id: u32, found: u32) {
    put(
        m,
        join(&entry(id), &[&[FOUND], &[0]]),
        found.to_be_bytes().to_vec(),
    );
}

/// Rewrites `01` as `recent` (oldest first), capped at [`KEEP`]; the
/// unnamed entries pushed out are removed.
fn set_order(m: &mut Items, mut recent: Vec<u32>) {
    let f = finds_of(m);
    let cut = recent.len().saturating_sub(KEEP);
    for id in recent.drain(..cut) {
        if f.finds.get(&id).is_some_and(|e| e.name.is_none()) {
            crate::tables::remove_under(m, &entry(id));
        }
    }
    let o = at(&[&[ORDER]]);
    let old: Vec<ItemKey> = under(m, &o, 1).map(|(k, _)| k.clone()).collect();
    for k in old {
        m.remove(&k);
    }
    markers(m, &o);
    for (i, id) in recent.iter().enumerate() {
        let k = key_number(i as u32 + 1).unwrap_or_default();
        put(m, join(&o, &[&k]), id_value(*id).unwrap_or_default());
    }
}

/// Moves `id` to the most recent position.
fn to_top(m: &mut Items, id: u32) {
    let mut recent = finds_of(m).recent;
    recent.retain(|&r| r != id);
    recent.push(id);
    set_order(m, recent);
}

/// §2.2 on `m`: a performed find; returns its entry id.
pub fn record_in(m: &mut Items, requests: &[StoredRequest], found: u32) -> u32 {
    let reqs = normalize(requests);
    let f = finds_of(m);
    let same = f.recent.iter().rev().copied().find(|id| {
        f.finds
            .get(id)
            .is_some_and(|e| e.name.is_none() && e.requests == reqs)
    });
    let id = match same {
        Some(id) => {
            set_found(m, id, found);
            id
        }
        None => add_entry(m, &reqs, found),
    };
    to_top(m, id);
    id
}

fn edit<T>(
    file: &mut Vec<u8>,
    layout: Layout,
    f: impl FnOnce(&mut Items) -> T,
) -> Result<T, UpdateError> {
    let before = node(file)?;
    let mut m = before.clone();
    let out = f(&mut m);
    if m != before {
        commit(file, &before, &m, layout)?;
    }
    Ok(out)
}

/// A find performed with `requests`, which found `found` records: added
/// at the top of the recent order, or moved there when identical to a
/// listed find. Returns the entry id.
pub fn record_find(
    file: &mut Vec<u8>,
    requests: &[StoredRequest],
    found: u32,
    layout: Layout,
) -> Result<u32, UpdateError> {
    edit(file, layout, |m| record_in(m, requests, found))
}

/// Saved find `id` was run from the menu: that entry moves to the top
/// (not copied). `false` when `id` has no entry.
pub fn run_saved_find(
    file: &mut Vec<u8>,
    id: u32,
    found: u32,
    layout: Layout,
) -> Result<bool, UpdateError> {
    edit(file, layout, |m| {
        if !finds_of(m).finds.contains_key(&id) {
            return false;
        }
        set_found(m, id, found);
        to_top(m, id);
        true
    })
}

/// *Enregistrer* in [`SAVE_TITLE`]: a new entry named `name`. Returns its
/// id.
pub fn save_find(
    file: &mut Vec<u8>,
    requests: &[StoredRequest],
    found: u32,
    name: &str,
    layout: Layout,
) -> Result<u32, UpdateError> {
    edit(file, layout, |m| save_in(m, requests, found, name))
}

/// [`save_find`] on `m`.
pub fn save_in(m: &mut Items, requests: &[StoredRequest], found: u32, name: &str) -> u32 {
    let id = add_entry(m, &normalize(requests), found);
    set_name(m, id, name);
    id
}

fn set_name(m: &mut Items, id: u32, name: &str) {
    let key = at(&[&[NAMES], &key_number(id).unwrap_or_default()]);
    put(m, key, encode_text(name));
}

/// *Enregistrer* after the manager's *Modifier…* (§2.3.1; 🔸 how FileMaker
/// stores a changed find is not observed): saved find `id` keeps its id,
/// gets `name`, and its requests, when they changed, are rewritten as a
/// new entry's. `false` when `id` is not a saved find.
pub fn update_saved_find(
    file: &mut Vec<u8>,
    id: u32,
    requests: &[StoredRequest],
    name: &str,
    layout: Layout,
) -> Result<bool, UpdateError> {
    edit(file, layout, |m| update_in(m, id, requests, name))
}

/// [`update_saved_find`] on `m`.
pub fn update_in(m: &mut Items, id: u32, requests: &[StoredRequest], name: &str) -> bool {
    let Some(was) = finds_of(m).finds.remove(&id).filter(|e| e.name.is_some()) else {
        return false;
    };
    let requests = normalize(requests);
    if normalize(&was.requests) != requests {
        write_requests(m, id, &requests);
    }
    if was.name.as_deref() != Some(name) {
        set_name(m, id, name);
    }
    true
}

/// *Supprimer* in the manager (🔸 not observed): the name `03/<id>`
/// goes, and the entry too unless it is in the recent order (it stays a
/// recent find). `false` when `id` is not a saved find.
pub fn delete_saved_find(file: &mut Vec<u8>, id: u32, layout: Layout) -> Result<bool, UpdateError> {
    edit(file, layout, |m| delete_in(m, id))
}

/// [`delete_saved_find`] on `m`.
pub fn delete_in(m: &mut Items, id: u32) -> bool {
    let f = finds_of(m);
    if f.finds.get(&id).is_none_or(|e| e.name.is_none()) {
        return false;
    }
    let name = at(&[&[NAMES], &key_number(id).unwrap_or_default()]);
    m.remove(&ItemKey::value(name));
    if !f.recent.contains(&id) {
        crate::tables::remove_under(m, &entry(id));
    }
    true
}

/// The criteria label (§2.2): ` ET ` within a request, `; OU ` between
/// requests. 🔸 omit requests and ranges are not marked.
pub fn criteria_label(requests: &[StoredRequest]) -> String {
    requests
        .iter()
        .map(|r| {
            r.criteria
                .iter()
                .map(|(_, t)| t.as_str())
                .collect::<Vec<_>>()
                .join(" ET ")
        })
        .collect::<Vec<_>>()
        .join("; OU ")
}

/// A recent find's label: its name for a saved find, else
/// [`criteria_label`].
pub fn label(f: &Find) -> String {
    f.name
        .clone()
        .unwrap_or_else(|| criteria_label(&f.requests))
}

/// What the session hides of the stored recent list.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FindSession {
    pub hidden: BTreeSet<u32>,
}

impl FindSession {
    /// *Effacer toutes les recherches récentes*: the session only.
    pub fn clear_recent(&mut self, f: &Finds) {
        self.hidden.extend(f.recent.iter().copied());
    }

    /// Entry `id` was run again: shown again.
    pub fn shown(&mut self, id: u32) {
        self.hidden.remove(&id);
    }
}

/// The menu *Recherches enregistrées* (§2.1).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Menu {
    /// (id, name), or empty for `<Aucun>`.
    pub saved: Vec<(u32, String)>,
    /// (id, label), most recent first, at most [`SHOWN`].
    pub recent: Vec<(u32, String)>,
    /// [`CLEAR_RECENT`] enabled.
    pub can_clear: bool,
}

pub fn menu(f: &Finds, s: &FindSession) -> Menu {
    let recent: Vec<_> = f
        .recent
        .iter()
        .rev()
        .filter(|id| !s.hidden.contains(id))
        .filter_map(|id| f.finds.get(id))
        .take(SHOWN)
        .map(|e| (e.id, label(e)))
        .collect();
    Menu {
        saved: f
            .saved()
            .map(|e| (e.id, e.name.clone().unwrap_or_default()))
            .collect(),
        can_clear: !recent.is_empty(),
        recent,
    }
}

/// The manager's summary (§2.3): `occ::field: [ text ]`, the occurrence on
/// the first criterion only; `; OU ` between requests. `names` gives
/// (occurrence name, field name).
pub fn summary(requests: &[StoredRequest], names: &dyn Fn(FieldRef) -> (String, String)) -> String {
    let mut first = true;
    requests
        .iter()
        .map(|r| {
            r.criteria
                .iter()
                .map(|(f, t)| {
                    let (occ, field) = names(*f);
                    let pre = if std::mem::take(&mut first) {
                        format!("{occ}::")
                    } else {
                        String::new()
                    };
                    format!("{pre}{field}: [ {t} ]")
                })
                .collect::<Vec<_>>()
                .join(" ET ")
        })
        .collect::<Vec<_>>()
        .join("; OU ")
}

/// *Afficher par :* in the manager.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum ManagerOrder {
    Name,
    /// *ordre de création* (the default).
    #[default]
    Creation,
    /// *tri personnalisé*: these ids first (🔸 kept in memory), then the
    /// others by creation.
    Custom(Vec<u32>),
}

/// One row of the manager.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManagerRow {
    pub id: u32,
    /// *Nom*.
    pub name: String,
    /// *Critères de requête de recherche (récapitulatif)*.
    pub summary: String,
}

/// The manager's rows (§2.3).
pub fn manager_rows(
    f: &Finds,
    order: &ManagerOrder,
    names: &dyn Fn(FieldRef) -> (String, String),
) -> Vec<ManagerRow> {
    let mut rows: Vec<ManagerRow> = f
        .saved()
        .map(|e| ManagerRow {
            id: e.id,
            name: e.name.clone().unwrap_or_default(),
            summary: summary(&e.requests, names),
        })
        .collect();
    match order {
        ManagerOrder::Name => rows.sort_by_cached_key(|r| collation_key(&r.name).0),
        ManagerOrder::Creation => {}
        ManagerOrder::Custom(ids) => {
            rows.sort_by_key(|r| ids.iter().position(|&i| i == r.id).unwrap_or(usize::MAX))
        }
    }
    rows
}

/// The occurrence and field names of `file` for [`summary`]; ids without a
/// name stay empty.
pub fn file_names(file: &[u8]) -> Result<impl Fn(FieldRef) -> (String, String), FileError> {
    let occs = crate::occurrences::read_occurrences(file)?;
    let mut fields: BTreeMap<(u32, u32), String> = BTreeMap::new();
    let mut occ_names = BTreeMap::new();
    for (id, o) in occs {
        if let Some(d) = o.def.as_ref() {
            for (fid, fd) in crate::fields::read_fields(file, d.table)?.fields {
                fields.insert((id, fid), fd.name);
            }
        }
        occ_names.insert(id, o.name);
    }
    Ok(move |f: FieldRef| {
        (
            occ_names.get(&f.occurrence).cloned().unwrap_or_default(),
            fields
                .get(&(f.occurrence, f.field))
                .cloned()
                .unwrap_or_default(),
        )
    })
}

/// The manager opened on `file` (step 149, *Modifier les recherches
/// enregistrées…*).
pub fn manager(file: &[u8], order: &ManagerOrder) -> Result<Vec<ManagerRow>, FileError> {
    let names = file_names(file)?;
    Ok(manager_rows(&read_finds(file)?, order, &names))
}

/// fmfind's requests (by field name) as stored ones, on occurrence `occ`
/// of table `table`; unknown fields are dropped.
pub fn by_name(
    file: &[u8],
    occ: u32,
    table: u32,
    requests: &[fmfind::Request],
) -> Result<Vec<StoredRequest>, FileError> {
    let ids: BTreeMap<String, u32> = crate::fields::read_fields(file, table)?
        .fields
        .into_iter()
        .map(|(id, f)| (f.name.to_lowercase(), id))
        .collect();
    Ok(requests
        .iter()
        .map(|r| StoredRequest {
            omit: r.omit,
            criteria: r
                .criteria
                .iter()
                .filter_map(|(n, t)| {
                    let field = *ids.get(&n.to_lowercase())?;
                    Some((
                        FieldRef {
                            occurrence: occ,
                            field,
                        },
                        t.clone(),
                    ))
                })
                .collect(),
        })
        .collect())
}
