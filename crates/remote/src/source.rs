//! A hosted file as an engine [`Database`]: one table per layout (its
//! fields as the layout shows them), loaded from the Data API, so Browse,
//! Find, sort, List and Table views work on it as on a local file. Changes
//! go back to the server with [`Remote::sync`]: new records are created,
//! edited ones patched (with their modification id, so someone else's
//! change is not overwritten), deleted ones deleted.
//!
//! Related fields (`Occurrence::Field`, first related record) are loaded
//! read-only; portals become a related table each (the rows of
//! `portalData`, matched to their record by a hidden key) drawn as a
//! portal under the fields; value lists of the layout's metadata become
//! the file's value lists, attached to their fields as pop-up menus or
//! drop-down lists.
//!
//! ponytail: a snapshot of each layout's records (up to [`MAX_RECORDS`]);
//! find and sort run on it locally. Server-side find for files larger than
//! that, and live refresh, come later. Portal rows are not written back:
//! what the Data API layout does not let write is read-only in the form,
//! and an edit that reached one all the same is an error of the sync.
//!
//! No edit is lost in silence: what [`Remote::sync`] could not send stays
//! different from [`Known`], so the next sync sends it again. When a
//! reply was lost, the record is read again before anything more of it is
//! sent; a new record is looked for on the server, and created again only
//! when nothing was added there since ([`Remote::doubts`] else).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicUsize, Ordering};

use engine::{Database, Field, Table};
use fmp12::layouts::{Bounds, Layout, LayoutObject, Part, anchor, field_flags};

use crate::{Client, Error, LayoutMeta, Query, RemoteRecord, Result};

/// Records loaded per layout.
pub const MAX_RECORDS: usize = 50_000;
const PAGE: usize = 1_000;
/// Above this many records to read again, the layout's pages are read.
const ONE_BY_ONE: usize = 20;

/// First table occurrence id (FileMaker's ids start at 128).
const TO_BASE: u32 = 128;

/// What the server last had for one record.
#[derive(Debug, Clone)]
struct Known {
    remote_id: u32,
    mod_id: u32,
    values: BTreeMap<u32, String>,
}

/// Why a record is to be read again ([`Remote::freshen`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stale {
    /// Written through this layout: the server may have filled in other
    /// fields (serial numbers, calculations).
    Filled,
    /// Written through another layout of the table, or the reply to a
    /// write was lost: read before anything more is sent.
    Unsure,
    /// Deleted through another layout of the table.
    Gone,
}

/// A new record sent, whose reply was lost.
#[derive(Debug, Clone)]
struct Unanswered {
    /// Its values as sent.
    sent: BTreeMap<u32, String>,
    /// The highest record id known on the server before.
    after: u32,
    /// The records found there since: it may be one of them.
    found: Vec<RemoteRecord>,
}

/// One layout of the hosted file and its engine table.
#[derive(Debug, Clone)]
pub struct RemoteLayout {
    pub name: String,
    pub table: u32,
    /// The table the server names for it: layouts with the same one show
    /// the same records.
    /// ponytail: those of another occurrence of the table are not known as
    /// such; an edit there gets 306 until Refresh from Server.
    source: String,
    /// Server record id → why it is to be read again.
    stale: BTreeMap<u32, Stale>,
    /// Engine record id → the creation that got no answer.
    unanswered: BTreeMap<u32, Unanswered>,
    /// Engine field id → Data API field name and whether it is written
    /// back (normal, not global, not a container; related fields are not
    /// loaded).
    fields: Vec<(u32, String, bool)>,
    /// Engine record id → the server's record.
    known: BTreeMap<u32, Known>,
    /// More records on the server than were loaded.
    pub truncated: bool,
    /// Hidden field holding the record's id on the server (portals match on it).
    key: u32,
    /// Container fields: uploaded when a file is put in them.
    containers: Vec<u32>,
    pub portals: Vec<RemotePortal>,
}

/// A portal of a layout, as a related table of its own.
#[derive(Debug, Clone)]
pub struct RemotePortal {
    /// `portalData` key: the portal's object name, else its occurrence.
    pub name: String,
    pub table: u32,
    /// Engine field id → `Occurrence::Field`; field 1 is the parent's key.
    fields: Vec<(u32, String)>,
}

/// A hosted file opened through the Data API.
#[derive(Debug)]
pub struct Remote {
    pub client: Client,
    pub layouts: Vec<RemoteLayout>,
}

/// Engine data type of a Data API field result. Values stay as the Data
/// API writes them: dates `MM/dd/yyyy` (the engine's US format), times
/// `HH:mm:ss`, numbers in JSON's notation.
fn data_type(result: &str) -> u8 {
    match result {
        "number" => 2,
        "date" => 3,
        "time" => 4,
        "timestamp" => 5,
        // Containers come as URLs, downloaded when a record is shown
        // ([`Remote::fetch_containers`]).
        "container" => 6,
        _ => 1,
    }
}

fn field(id: u32, name: &str, kind: u8, dt: u8, reps: u32) -> Field {
    let mut options = vec![kind, dt];
    // Repetitions: options bytes 24–25, as fmp12::schema::Field reads them.
    options.resize(26, 0);
    options[24..26].copy_from_slice(&(reps.min(u16::MAX as u32) as u16).to_be_bytes());
    let def = fmp12::schema::Field {
        name: name.into(),
        options,
        ..Default::default()
    };
    Field {
        id,
        name: name.into(),
        kind: def.kind(),
        data_type: def.data_type(),
        calc: None,
        auto_calc: None,
        validation_calc: None,
        range: None,
        context: 0,
        def,
    }
}

/// The flags of a field entered to copy from it only, or of any field.
fn read_only(on: bool) -> u64 {
    if on { field_flags::FO_BROWSE_SELECT } else { 0 }
}

/// A plain form layout: one label and one edit box per field.
/// The fields but `editable` are read-only.
fn form(
    id: u32,
    name: &str,
    to: u32,
    fields: &[(u32, String, bool)],
    editable: impl Fn(u32) -> bool,
) -> Layout {
    let row = 28.0;
    let mut objects = Vec::new();
    for (i, (f, n, _)) in fields.iter().enumerate() {
        let top = 10.0 + i as f64 * row;
        objects.push(LayoutObject {
            id: 2 * i as u64 + 1,
            kind: 2,
            bounds: Bounds {
                top,
                left: 10.0,
                bottom: top + 20.0,
                right: 150.0,
            },
            text: Some(n.clone()),
            ..Default::default()
        });
        objects.push(LayoutObject {
            id: 2 * i as u64 + 2,
            kind: 1,
            bounds: Bounds {
                top,
                left: 160.0,
                bottom: top + 20.0,
                right: 460.0,
            },
            field: Some((to as u64, *f as u64, 1)),
            field_flags: read_only(!editable(*f)),
            ..Default::default()
        });
    }
    Layout {
        id,
        name: name.into(),
        table_occurrence: to as u64,
        width: 480.0,
        parts: vec![Part {
            kind: 4,
            top: 0.0,
            height: 20.0 + fields.len() as f64 * row,
            ..Default::default()
        }],
        objects,
        ..Default::default()
    }
}

/// Engine table and layout for one Data API layout.
fn layout_table(
    i: usize,
    (name, source): (&str, &str),
    meta: &LayoutMeta,
) -> (RemoteLayout, Table, Layout) {
    let table = i as u32 + 1;
    let mut fields = Vec::new();
    let mut engine_fields = Vec::new();
    for m in &meta.fields {
        let id = engine_fields.len() as u32 + 1;
        let kind = if m.kind == "normal" { 1 } else { 2 };
        engine_fields.push(field(
            id,
            &m.name,
            kind,
            data_type(&m.result),
            m.repetitions,
        ));
        // Related fields show the first related record, read-only.
        let related = m.name.contains("::");
        fields.push((
            id,
            m.name.clone(),
            m.kind == "normal" && !m.global && m.result != "container" && !related,
        ));
    }
    let containers: Vec<u32> = meta
        .fields
        .iter()
        .zip(&fields)
        .filter(|(m, _)| {
            m.result == "container" && m.kind == "normal" && !m.global && !m.name.contains("::")
        })
        .map(|(_, (id, _, _))| *id)
        .collect();
    let key = engine_fields.len() as u32 + 1;
    engine_fields.push(field(key, "__key", 1, 1, 1));
    let to = TO_BASE + i as u32;
    let editable = |f| containers.contains(&f) || fields.iter().any(|x| x.0 == f && x.2);
    let layout = form(i as u32 + 1, name, to, &fields, editable);
    (
        RemoteLayout {
            name: name.into(),
            table,
            source: source.into(),
            stale: BTreeMap::new(),
            unanswered: BTreeMap::new(),
            fields,
            known: BTreeMap::new(),
            truncated: false,
            key,
            containers,
            portals: Vec::new(),
        },
        Table::new(table, name, engine_fields),
        layout,
    )
}

/// Value lists of the layout's metadata: the file's value lists (by name,
/// shared between layouts), on their fields as drop-down lists or pop-up
/// menus as the field's display type says.
fn attach_value_lists(meta: &LayoutMeta, l: &RemoteLayout, layout: &mut Layout, db: &mut Database) {
    for m in &meta.fields {
        let (Some(name), Some((fid, _, _))) = (
            m.value_list.as_ref(),
            l.fields.iter().find(|(_, n, _)| *n == m.name),
        ) else {
            continue;
        };
        let Some(values) = meta.value_lists.get(name) else {
            continue;
        };
        let id = match db.value_lists.iter().find(|v| v.name == *name) {
            Some(v) => v.id,
            None => {
                let id = db.value_lists.len() as u32 + 1;
                db.value_lists.push(fmp12::valuelists::ValueList {
                    id,
                    name: name.clone(),
                    source: fmp12::valuelists::Source::Custom(values.join("\r")),
                    raw: Vec::new(),
                });
                id
            }
        };
        let display = match m.display.as_str() {
            "popupMenu" | "checkBox" | "radioButtons" | "selectionList" => 2,
            _ => 1,
        };
        for o in layout
            .objects
            .iter_mut()
            .filter(|o| o.field.is_some_and(|f| f.1 == *fid as u64))
        {
            o.value_list = Some(id);
            o.display = display;
        }
    }
}

/// The layout's portals: a related table each (key → parent), drawn as a
/// portal of five rows below the fields, with a header of field names.
fn add_portals(meta: &LayoutMeta, l: &mut RemoteLayout, layout: &mut Layout, db: &mut Database) {
    let lto = layout.table_occurrence as u32;
    let mut top = layout.parts.first().map_or(0.0, |p| p.height) + 10.0;
    for (name, pfields) in &meta.portals {
        let n = db.tables.len() as u32;
        let (tid, pto) = (10_000 + n, 2048 + n);
        let mut fields = vec![field(1, "__parent", 1, 1, 1)];
        let mut names = Vec::new();
        for (k, m) in pfields.iter().enumerate() {
            let id = k as u32 + 2;
            fields.push(field(id, &m.name, 1, data_type(&m.result), 1));
            names.push((id, m.name.clone()));
        }
        db.tables.push(Table::new(tid, name, fields));
        db.occurrences.push(fmp12::graph::TableOccurrence {
            id: pto,
            name: name.clone(),
            base_table: tid,
            ..Default::default()
        });
        db.relationships.push(fmp12::graph::Relationship {
            id: db.relationships.len() as u32 + 1,
            left: lto,
            right: pto,
            predicates: vec![fmp12::graph::Predicate {
                op: fmp12::graph::JoinOp::Equal,
                left_field: l.key,
                right_field: 1,
            }],
            left_sort: Vec::new(),
            right_sort: Vec::new(),
            raw: Vec::new(),
        });
        // Header, then the portal and its fields (bounds inside the portal).
        let rows = 5u32;
        let width = 460.0 / names.len().max(1) as f64;
        let next = |layout: &Layout| layout.objects.iter().map(|o| o.id).max().unwrap_or(0) + 1;
        let title = next(layout);
        layout.objects.push(LayoutObject {
            id: title,
            kind: 2,
            bounds: Bounds {
                top,
                left: 10.0,
                bottom: top + 20.0,
                right: 470.0,
            },
            text: Some(name.clone()),
            ..Default::default()
        });
        top += 22.0;
        for (k, (_, n)) in names.iter().enumerate() {
            let id = next(layout);
            let left = 10.0 + k as f64 * width;
            layout.objects.push(LayoutObject {
                id,
                kind: 2,
                bounds: Bounds {
                    top,
                    left,
                    bottom: top + 18.0,
                    right: left + width,
                },
                text: Some(n.rsplit("::").next().unwrap_or(n).to_string()),
                ..Default::default()
            });
        }
        top += 20.0;
        let portal = next(layout);
        let row = 24.0;
        layout.objects.push(LayoutObject {
            id: portal,
            kind: 9,
            bounds: Bounds {
                top,
                left: 10.0,
                bottom: top + row * rows as f64,
                right: 470.0,
            },
            portal: Some((pto as u64, rows, 1)),
            // Its rows are not deleted from here.
            portal_flags: fmp12::layouts::portal_flags::NEW,
            ..Default::default()
        });
        for (k, (fid, _)) in names.iter().enumerate() {
            let id = next(layout);
            let left = k as f64 * width;
            layout.objects.push(LayoutObject {
                id,
                kind: 1,
                parent: Some(portal),
                bounds: Bounds {
                    top: 2.0,
                    left: left + 2.0,
                    bottom: row - 2.0,
                    right: left + width - 2.0,
                },
                field: Some((pto as u64, *fid as u64, 1)),
                field_flags: read_only(true),
                ..Default::default()
            });
        }
        top += row * rows as f64 + 10.0;
        l.portals.push(RemotePortal {
            name: name.clone(),
            table: tid,
            fields: names,
        });
    }
    if let Some(p) = layout.parts.first_mut() {
        p.height = p.height.max(top);
    }
}

/// Engine values of a record (repetitions `Field(2)`… as rep keys).
fn values(l: &RemoteLayout, r: &RemoteRecord) -> BTreeMap<u32, String> {
    let mut out = BTreeMap::new();
    for (id, name, _) in &l.fields {
        if let Some(v) = r.fields.get(name)
            && !v.is_empty()
        {
            out.insert(*id, v.clone());
        }
        for (k, v) in &r.fields {
            if let Some(rep) = k
                .strip_prefix(name.as_str())
                .and_then(|s| s.strip_prefix('('))
                .and_then(|s| s.strip_suffix(')'))
                .and_then(|s| s.parse::<u32>().ok())
                && rep > 1
                && !v.is_empty()
            {
                out.insert(engine::rep_key(*id, rep), v.clone());
            }
        }
    }
    out
}

/// The Data API name of an engine value key (`Field(2)` for repetition 2).
fn api_name(l: &RemoteLayout, key: u32) -> Option<(String, bool)> {
    let (id, rep) = engine::split_rep_key(key);
    let (_, name, writable) = l.fields.iter().find(|(f, _, _)| *f == id)?;
    Some(if rep > 1 {
        (format!("{name}({rep})"), *writable)
    } else {
        (name.clone(), *writable)
    })
}

/// The value of `key`, "" without one.
fn at(values: &BTreeMap<u32, String>, key: u32) -> &str {
    values.get(&key).map_or("", String::as_str)
}

/// The keys of the values `row` has otherwise than `known`, but the
/// hidden one: what is not on the server yet.
fn pending(
    l: &RemoteLayout,
    row: &BTreeMap<u32, String>,
    known: &BTreeMap<u32, String>,
) -> Vec<u32> {
    let keys: BTreeSet<u32> = row.keys().chain(known.keys()).copied().collect();
    let differs = |k: &u32| *k != l.key && at(row, *k) != at(known, *k);
    keys.into_iter().filter(differs).collect()
}

impl Remote {
    /// Loads every layout of the file (fields and records) into a new
    /// engine database. Layouts the account cannot read are skipped.
    pub fn open(client: Client) -> Result<(Remote, Database)> {
        Remote::open_counting(client, &AtomicUsize::new(0))
    }

    /// [`Remote::open`], counting the records loaded in `loaded` (for a
    /// progress indicator while it runs on another thread).
    pub fn open_counting(client: Client, loaded: &AtomicUsize) -> Result<(Remote, Database)> {
        let names = client.layout_tables()?;
        let mut db = Database {
            tables: Vec::new(),
            occurrences: Vec::new(),
            relationships: Vec::new(),
            layouts: Vec::new(),
            themes: Vec::new(),
            value_lists: Vec::new(),
            accounts: Vec::new(),
            privilege_sets: Vec::new(),
            // The Data API's formats: MM/dd/yyyy, HH:mm:ss.
            locale: fmp12::schema::Locale {
                am: String::new(),
                pm: String::new(),
                ..Default::default()
            },
            data_entry: Default::default(),
            // Its schema is the server's.
            access: engine::Access {
                hosted: true,
                ..Default::default()
            },
            custom_functions: Default::default(),
            base_folder: String::new(),
            container_dir: None,
            container_folders: Vec::new(),
            open_folders: Default::default(),
            encrypted_at_rest: false,
            pictures: Default::default(),
            saved: Default::default(),
            recalc: Default::default(),
            windows: Default::default(),
            external_lists: Default::default(),
            scripts: Vec::new(),
            external: Default::default(),
            closed: Vec::new(),
            origin: None,
            reached: Default::default(),
            joins: Default::default(),
            visited: Default::default(),
            auto_off: Default::default(),
            typed: Default::default(),
        };
        let mut layouts = Vec::new();
        for (name, source) in names {
            let meta = match client.layout(&name) {
                Ok(m) => m,
                Err(e) if e.code().is_some() => continue,
                Err(e) => return Err(e),
            };
            let i = layouts.len();
            let (mut rl, table, mut layout) = layout_table(i, (&name, &source), &meta);
            db.occurrences.push(fmp12::graph::TableOccurrence {
                id: TO_BASE + i as u32,
                name: name.clone(),
                base_table: table.id,
                ..Default::default()
            });
            db.tables.push(table);
            attach_value_lists(&meta, &rl, &mut layout, &mut db);
            add_portals(&meta, &mut rl, &mut layout, &mut db);
            rl.truncated = load(&client, &mut rl, &mut db, loaded)?;
            // FileMaker's default anchors (LAY-06 §2.1).
            for o in &mut layout.objects {
                o.options |= anchor::LEFT | anchor::TOP;
            }
            db.layouts.push(layout);
            layouts.push(rl);
        }
        Ok((Remote { client, layouts }, db))
    }

    /// Sends the changes made to `db` since the last load or sync. Returns
    /// the errors (a record changed on the server meanwhile: 306); the
    /// other changes still go through, unless the server cannot be reached
    /// or the session expired. What failed is sent again by the next sync.
    pub fn sync(&mut self, db: &mut Database) -> Vec<Error> {
        let mut errors = Vec::new();
        for i in 0..self.layouts.len() {
            self.look_for_unanswered(i, &mut errors);
            if errors.last().is_some_and(Error::stops) {
                return errors;
            }
            let l = &self.layouts[i];
            let Some(t) = db.table(l.table) else { continue };
            let present: BTreeSet<u32> = t.records.iter().map(|r| r.id).collect();
            let gone: Vec<(u32, u32)> = (l.known.iter())
                .filter(|(id, _)| !present.contains(id))
                .map(|(id, k)| (*id, k.remote_id))
                .collect();
            let changed: Vec<usize> = (t.records.iter().enumerate())
                .filter(|(_, r)| match l.known.get(&r.id) {
                    Some(k) => r.values != k.values && !pending(l, &r.values, &k.values).is_empty(),
                    None => !l.unanswered.contains_key(&r.id),
                })
                .map(|(index, _)| index)
                .collect();
            for (id, remote_id) in gone {
                match self.client.delete(&self.layouts[i].name, remote_id) {
                    // Deleted, or no longer there (101).
                    Err(e) if e.code() != Some(101) => errors.push(e),
                    _ => {
                        self.layouts[i].known.remove(&id);
                        self.written(i, remote_id, Stale::Gone);
                    }
                }
                if errors.last().is_some_and(Error::stops) {
                    return errors;
                }
            }
            for index in changed {
                self.send(i, db, index, &mut errors);
                if errors.last().is_some_and(Error::stops) {
                    return errors;
                }
            }
        }
        errors
    }

    /// Record `remote_id` was written through layout `i`: the layouts of
    /// the same table read it again.
    fn written(&mut self, i: usize, remote_id: u32, how: Stale) {
        let source = self.layouts[i].source.clone();
        for (j, l) in self.layouts.iter_mut().enumerate() {
            if j == i && how == Stale::Gone {
                l.stale.remove(&remote_id);
            } else if j == i {
                l.stale.insert(remote_id, how);
            } else if !source.is_empty() && l.source == source {
                let how = match how {
                    Stale::Gone => Stale::Gone,
                    _ => Stale::Unsure,
                };
                l.stale.insert(remote_id, how);
            }
        }
    }

    /// The server's record ids known through the layouts of `i`'s table.
    fn known_ids(&self, i: usize) -> BTreeSet<u32> {
        let source = &self.layouts[i].source;
        let same = |j: usize, l: &RemoteLayout| j == i || !source.is_empty() && l.source == *source;
        (self.layouts.iter().enumerate())
            .filter(|(j, l)| same(*j, l))
            .flat_map(|(_, l)| l.known.values().map(|k| k.remote_id))
            .collect()
    }

    /// New records of layout `i` whose creation got no answer: when nothing
    /// was added on the server since, the creation did not happen and the
    /// record is sent again; else it is for the user to say
    /// ([`Self::doubts`]).
    /// ponytail: the last page of the records only; more were added since
    /// the loss when none of it was known before.
    fn look_for_unanswered(&mut self, i: usize, errors: &mut Vec<Error>) {
        if self.layouts[i].unanswered.is_empty() {
            return;
        }
        let page = |offset, limit| {
            let q = Query {
                offset,
                limit: Some(limit),
                ..Default::default()
            };
            self.client.records(&self.layouts[i].name, &q)
        };
        let last = page(1, 1).and_then(|p| page(p.found.saturating_sub(PAGE / 2).max(1), PAGE));
        let last = match last {
            Ok(p) => p.records,
            Err(e) => return errors.push(e),
        };
        let known = self.known_ids(i);
        let l = &mut self.layouts[i];
        l.unanswered.retain(|_, u| {
            let new = |r: &&RemoteRecord| r.id > u.after && !known.contains(&r.id);
            u.found = last.iter().filter(new).cloned().collect();
            if !u.found.is_empty() {
                errors.push(Error::Unconfirmed);
            }
            !u.found.is_empty()
        });
    }

    /// Sends what record `index` of layout `i` has that the server has not.
    fn send(&mut self, i: usize, db: &mut Database, index: usize, errors: &mut Vec<Error>) {
        let table = self.layouts[i].table;
        let row = |db: &Database| -> Option<(u32, BTreeMap<u32, String>)> {
            let r = db.table(table)?.records.get(index)?;
            Some((r.id, r.values.clone()))
        };
        let Some((id, _)) = row(db) else { return };
        // Someone, or a lost reply, may have changed it: where it stands.
        if let Some(rid) = self.layouts[i].known.get(&id).map(|k| k.remote_id)
            && matches!(
                self.layouts[i].stale.get(&rid),
                Some(Stale::Unsure | Stale::Gone)
            )
        {
            match self.client.record(&self.layouts[i].name, rid) {
                Ok(r) => self.take(i, db, rid, Some(&r)),
                Err(e) => {
                    errors.push(e);
                    return;
                }
            };
        }
        let Some((_, values)) = row(db) else { return };
        let l = &self.layouts[i];
        let old = l.known.get(&id).cloned();
        let empty = BTreeMap::new();
        let before = old.as_ref().map_or(&empty, |k| &k.values);
        // The server's values once this is sent; what does not go keeps its
        // old value here, and is sent again by the next sync.
        let mut now = values.clone();
        let keep_old = |now: &mut BTreeMap<u32, String>, k: u32| match before.get(&k) {
            Some(v) => now.insert(k, v.clone()),
            None => now.remove(&k),
        };
        let mut fields = Vec::new();
        // Files: uploaded (or taken out) once the record is on the server.
        let mut files = Vec::new();
        for k in pending(l, &values, before) {
            let Some((name, writable)) = api_name(l, k) else {
                continue;
            };
            let (f, rep) = engine::split_rep_key(k);
            let v = at(&values, k);
            if writable {
                fields.push((name, v.to_string()));
            } else if l.containers.contains(&f) {
                let data = match db.value_rep(table, index, f, rep) {
                    calc::Value::Container(c) if !c.data.is_empty() => {
                        Some((c.name.clone(), c.data.clone()))
                    }
                    _ => None,
                };
                if v.is_empty() || data.is_some() {
                    files.push((k, name, data.filter(|_| !v.is_empty())));
                } else {
                    errors.push(Error::NotSendable(name));
                    keep_old(&mut now, k);
                }
            } else if old.is_some() {
                // A new record's are the server's to fill in.
                errors.push(Error::NotSendable(name));
                keep_old(&mut now, k);
            }
        }
        let name = l.name.clone();
        let done = match &old {
            Some(o) if fields.is_empty() => Ok((o.remote_id, o.mod_id)),
            Some(o) => (self.client)
                .edit(&name, o.remote_id, &fields, Some(o.mod_id))
                .map(|m| (o.remote_id, m)),
            None => self.client.create(&name, &fields),
        };
        let (remote_id, mut mod_id) = match done {
            Ok(d) => d,
            Err(e) => {
                match &old {
                    Some(o) if e.unsure() => self.written(i, o.remote_id, Stale::Unsure),
                    None if e.unsure() => {
                        let after = self.known_ids(i).last().copied().unwrap_or(0);
                        for (k, ..) in &files {
                            now.remove(k);
                        }
                        let u = Unanswered {
                            sent: now,
                            after,
                            found: Vec::new(),
                        };
                        self.layouts[i].unanswered.insert(id, u);
                    }
                    _ => {}
                }
                errors.push(e);
                return;
            }
        };
        let (mut wrote, mut how) = (old.is_none() || !fields.is_empty(), Stale::Filled);
        for (k, field, data) in files {
            let (f, rep) = engine::split_rep_key(k);
            let plain = |l: &RemoteLayout| l.fields.iter().find(|x| x.0 == f).map(|x| x.1.clone());
            let sent = match data {
                Some((file, data)) => {
                    let to = plain(&self.layouts[i]).unwrap_or_default();
                    self.client.upload(&name, remote_id, &to, rep, &file, &data)
                }
                None => {
                    (self.client).edit(&name, remote_id, &[(field, String::new())], Some(mod_id))
                }
            };
            match sent {
                Ok(m) => {
                    wrote = true;
                    // Some servers give no modification id for an upload.
                    if m == 0 {
                        how = Stale::Unsure;
                    } else {
                        mod_id = m;
                    }
                }
                Err(e) => {
                    if e.unsure() {
                        (wrote, how) = (true, Stale::Unsure);
                    }
                    errors.push(e);
                    keep_old(&mut now, k);
                }
            }
        }
        let known = Known {
            remote_id,
            mod_id,
            values: now,
        };
        self.layouts[i].known.insert(id, known);
        if wrote {
            self.written(i, remote_id, how);
        }
    }

    /// Record `rid` of layout `i` as the server has it now (`None`: no
    /// longer there), taken into `db`. Edits not sent yet stay, and stay to
    /// be sent; when the server's value of one changed meanwhile, nothing
    /// is taken: the edit is then refused (306) for the user to see.
    fn take(&mut self, i: usize, db: &mut Database, rid: u32, fresh: Option<&RemoteRecord>) {
        let l = &mut self.layouts[i];
        let Some(t) = db.tables.iter_mut().find(|t| t.id == l.table) else {
            return;
        };
        let id = l.known.iter().find(|(_, k)| k.remote_id == rid);
        let id = id.map(|(id, _)| *id);
        let place = id.and_then(|id| t.records.iter().position(|r| r.id == id));
        let edits = match (id, place) {
            (Some(id), Some(p)) => pending(l, &t.records[p].values, &l.known[&id].values),
            _ => Vec::new(),
        };
        let Some(fresh) = fresh else {
            // With an edit waiting it stays, for the sync to say 101.
            if !edits.is_empty() {
                return;
            }
            l.stale.remove(&rid);
            if let Some(id) = id {
                l.known.remove(&id);
            }
            if let Some(p) = place {
                t.records.remove(p);
                portal_rows(l, db, rid, None);
            }
            return;
        };
        let (Some(id), Some(p)) = (id, place) else {
            l.stale.remove(&rid);
            // Deleted here: that is still to be sent.
            if id.is_none() {
                put(l, db, fresh);
            }
            return;
        };
        let old = &l.known[&id];
        // Older than what is here: not the last word on it.
        if fresh.mod_id < old.mod_id {
            l.stale.remove(&rid);
            return;
        }
        let was = &t.records[p].values;
        let mut known = values(l, fresh);
        known.insert(l.key, rid.to_string());
        let mut row = known.clone();
        let set = |m: &mut BTreeMap<u32, String>, k: u32, v: &str| match v.is_empty() {
            true => m.remove(&k),
            false => m.insert(k, v.to_string()),
        };
        let file = |k: u32| l.containers.contains(&engine::split_rep_key(k).0);
        for k in &edits {
            if file(*k) {
                // An upload carries no modification id: it is sent again.
                set(&mut known, *k, at(&old.values, *k));
            } else if at(&known, *k) != at(was, *k) && at(&known, *k) != at(&old.values, *k) {
                return;
            }
            set(&mut row, *k, at(was, *k));
        }
        // Files downloaded, or just uploaded, are the server's still.
        if fresh.mod_id == old.mod_id {
            for (k, v) in was.iter().filter(|(k, v)| file(**k) && !v.is_empty()) {
                if !edits.contains(k) && known.contains_key(k) {
                    known.insert(*k, v.clone());
                    row.insert(*k, v.clone());
                }
            }
        }
        if t.records[p].values != row {
            t.records[p].values = row;
        }
        let known = Known {
            remote_id: rid,
            mod_id: fresh.mod_id,
            values: known,
        };
        l.known.insert(id, known);
        l.stale.remove(&rid);
        portal_rows(l, db, rid, Some(fresh));
    }

    /// Whether [`Self::freshen`] has something to read for this table.
    pub fn stale(&self, table: u32) -> bool {
        self.layout_of(table).is_some_and(|l| !l.stale.is_empty())
    }

    /// Reads again the records of a table written since they were loaded,
    /// through its layout (what the server filled in) or through another
    /// one of the same table. To call when the layout is shown and nothing
    /// waits to be sent. Records may leave the table, or join it.
    /// ponytail: on the caller's thread.
    pub fn freshen(&mut self, db: &mut Database, table: u32) -> Result<()> {
        let Some(i) = self.layouts.iter().position(|l| l.table == table) else {
            return Ok(());
        };
        let name = self.layouts[i].name.clone();
        let stale = self.layouts[i].stale.clone();
        let (gone, mut read): (Vec<_>, Vec<_>) =
            stale.into_iter().partition(|(_, how)| *how == Stale::Gone);
        for (rid, _) in gone {
            self.take(i, db, rid, None);
        }
        if read.len() > ONE_BY_ONE {
            let mut found = BTreeMap::new();
            let wanted: BTreeSet<u32> = read.iter().map(|r| r.0).collect();
            pages(&self.client, &name, &AtomicUsize::new(0), |r| {
                if wanted.contains(&r.id) {
                    found.insert(r.id, r.clone());
                }
            })?;
            for (rid, r) in &found {
                self.take(i, db, *rid, Some(r));
            }
            read.retain(|r| !found.contains_key(&r.0));
        }
        for (rid, _) in read {
            let fresh = match self.client.record(&name, rid) {
                Ok(r) => Some(r),
                Err(e) if e.code() == Some(101) => None,
                Err(e) => return Err(e),
            };
            self.take(i, db, rid, fresh.as_ref());
        }
        Ok(())
    }

    /// The new records the server did not confirm, with what was added
    /// there since: (table, record id, records found). The user says which
    /// one it is, if any ([`Self::settle`]).
    pub fn doubts(&self) -> impl Iterator<Item = (u32, u32, &[RemoteRecord])> {
        self.layouts.iter().flat_map(|l| {
            let asked = l.unanswered.iter().filter(|(_, u)| !u.found.is_empty());
            asked.map(|(id, u)| (l.table, *id, &u.found[..]))
        })
    }

    /// The answer to one of [`Self::doubts`]: the new record is `found` on
    /// the server, or it is not there and the next sync creates it.
    pub fn settle(&mut self, db: &mut Database, table: u32, id: u32, found: Option<u32>) {
        let Some(i) = self.layouts.iter().position(|l| l.table == table) else {
            return;
        };
        let Some(u) = self.layouts[i].unanswered.remove(&id) else {
            return;
        };
        let Some(r) = found.and_then(|rid| u.found.iter().find(|r| r.id == rid)) else {
            return;
        };
        let known = Known {
            remote_id: r.id,
            mod_id: r.mod_id,
            values: u.sent,
        };
        self.layouts[i].known.insert(id, known);
        self.written(i, r.id, Stale::Filled);
        self.take(i, db, r.id, Some(r));
    }

    /// Reloads one layout's records from the server (after a conflict, or
    /// to see other users' changes). What was not sent is dropped. On an
    /// error the records stay as they were.
    pub fn refresh(&mut self, db: &mut Database, table: u32) -> Result<()> {
        let Some(l) = self.layouts.iter_mut().find(|l| l.table == table) else {
            return Ok(());
        };
        let mut ids: Vec<u32> = l.portals.iter().map(|p| p.table).collect();
        ids.push(table);
        let was = l.clone();
        let mut records = Vec::new();
        for t in db.tables.iter_mut().filter(|t| ids.contains(&t.id)) {
            records.push((t.id, std::mem::take(&mut t.records)));
        }
        l.known.clear();
        l.stale.clear();
        l.unanswered.clear();
        match load(&self.client, l, db, &AtomicUsize::new(0)) {
            Ok(more) => {
                l.truncated = more;
                Ok(())
            }
            Err(e) => {
                *l = was;
                for (id, r) in records {
                    if let Some(t) = db.tables.iter_mut().find(|t| t.id == id) {
                        t.records = r;
                    }
                }
                Err(e)
            }
        }
    }

    /// The layout of an engine table.
    pub fn layout_of(&self, table: u32) -> Option<&RemoteLayout> {
        self.layouts.iter().find(|l| l.table == table)
    }

    /// Downloads the containers of one record (their values are the
    /// server's URLs until then) into the record. Returns how many came.
    /// ponytail: on the caller's thread, one record at a time.
    pub fn fetch_containers(
        &mut self,
        db: &mut Database,
        table: u32,
        record: usize,
    ) -> Result<usize> {
        let Some(t) = db.table(table) else {
            return Ok(0);
        };
        let urls: Vec<(u32, String)> = t
            .fields
            .iter()
            .filter(|f| f.data_type == fmp12::schema::DataType::Container)
            .filter_map(|f| {
                let v = t.records.get(record)?.values.get(&f.id)?;
                v.starts_with("http").then(|| (f.id, v.clone()))
            })
            .collect();
        let values = |db: &Database| -> Option<(u32, BTreeMap<u32, String>)> {
            let r = db.table(table)?.records.get(record)?;
            Some((r.id, r.values.clone()))
        };
        for (f, url) in &urls {
            let data = self.client.container(url)?;
            let path = url.split('?').next().unwrap_or(url);
            let name = path.rsplit('/').next().unwrap_or("file").to_string();
            let before = values(db);
            db.insert_file(table, record, *f, 1, &name, data);
            // What came is not sent back; anything else that waits to be
            // sent (a file whose upload failed) still is.
            if let (Some((_, before)), Some((id, now))) = (before, values(db))
                && let Some(l) = self.layouts.iter_mut().find(|l| l.table == table)
                && let Some(k) = l.known.get_mut(&id)
            {
                let new = now.into_iter().filter(|(f, v)| before.get(f) != Some(v));
                k.values.extend(new);
            }
        }
        Ok(urls.len())
    }
}

/// Calls `each` on a layout's records, page by page; true when there were
/// more than [`MAX_RECORDS`].
fn pages(
    client: &Client,
    layout: &str,
    loaded: &AtomicUsize,
    mut each: impl FnMut(&RemoteRecord),
) -> Result<bool> {
    let mut offset = 1;
    loop {
        let page = client.records(
            layout,
            &Query {
                offset,
                limit: Some(PAGE),
                ..Default::default()
            },
        )?;
        let n = page.records.len();
        page.records.iter().for_each(&mut each);
        loaded.fetch_add(n, Ordering::Relaxed);
        offset += n;
        if n < PAGE || offset > page.found {
            return Ok(false);
        }
        if offset > MAX_RECORDS {
            return Ok(true);
        }
    }
}

/// Loads a layout's records into its table, and their portal rows into
/// the portals' tables; true when there were more records.
fn load(
    client: &Client,
    l: &mut RemoteLayout,
    db: &mut Database,
    loaded: &AtomicUsize,
) -> Result<bool> {
    let name = l.name.clone();
    pages(client, &name, loaded, |r| put(l, db, r))
}

/// A record of the server, new here.
fn put(l: &mut RemoteLayout, db: &mut Database, r: &RemoteRecord) {
    add_portal_rows(l, db, r);
    let Some(t) = db.tables.iter_mut().find(|t| t.id == l.table) else {
        return;
    };
    let i = t.new_record();
    let mut v = values(l, r);
    v.insert(l.key, r.id.to_string());
    t.records[i].values = v.clone();
    l.known.insert(
        t.records[i].id,
        Known {
            remote_id: r.id,
            mod_id: r.mod_id,
            values: v,
        },
    );
}

/// The portal rows of record `rid` replaced by those of `fresh`.
fn portal_rows(l: &RemoteLayout, db: &mut Database, rid: u32, fresh: Option<&RemoteRecord>) {
    let key = rid.to_string();
    for p in &l.portals {
        if let Some(pt) = db.tables.iter_mut().find(|t| t.id == p.table) {
            pt.records.retain(|r| r.values.get(&1) != Some(&key));
        }
    }
    if let Some(r) = fresh {
        add_portal_rows(l, db, r);
    }
}

fn add_portal_rows(l: &RemoteLayout, db: &mut Database, r: &RemoteRecord) {
    let key = r.id.to_string();
    for p in &l.portals {
        let Some(pt) = db.tables.iter_mut().find(|t| t.id == p.table) else {
            continue;
        };
        for row in r.portals.get(&p.name).into_iter().flatten() {
            let j = pt.new_record();
            let mut v = BTreeMap::from([(1, key.clone())]);
            for (fid, name) in &p.fields {
                if let Some(x) = row.fields.get(name).filter(|x| !x.is_empty()) {
                    v.insert(*fid, x.clone());
                }
            }
            pt.records[j].values = v;
        }
    }
}
