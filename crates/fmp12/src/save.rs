//! Writing record data: value encoding, record-id sets, and rebuilding a
//! file with new table contents. See `docs/FORMAT.md` §13.

use std::collections::{BTreeMap, BTreeSet};

use crate::schema::{self, Records};
use crate::write::{self, Entry, Item};
use crate::{Error, File, XOR, int_path};

/// Values longer than this many bytes move to a sub-path, in chunks of
/// this size.
const INLINE_MAX: usize = 1000;

/// Path element spelling of an integer: the key number of STO-04 §2.5,
/// 1 byte below 128, `80 00` plus (n − 128) below 16 512, then
/// `C0 00 00` plus (n − 16 512); the inverse of [`crate::path_int`] below
/// 16 512, of [`key_int`] everywhere. ponytail: `FF FF FF` past the
/// 3-byte range (4 210 815), never reached by a real table.
pub fn path_elem(n: u32) -> Vec<u8> {
    fmstore::tables::key_number(n).unwrap_or_else(|| vec![0xFF, 0xFF, 0xFF])
}

/// A record id (or any key number) read from a path element: the key
/// number of STO-04 §2.5, else [`crate::path_int`] (the 2-byte `C0 xx`
/// spelling BaseCraft wrote for ids from 16 512 before).
pub fn key_int(b: &[u8]) -> Option<u32> {
    fmstore::tables::parse_key_number(b).or_else(|| crate::path_int(b))
}

/// An id in a catalog (display order, name index, last id): its length,
/// then the path integer: `01 7F` = 127, `02 80 03` = 131 (FileMaker's
/// base table catalog `[3].[16].[1]`). Below 128 it is [`len_int`].
pub fn id_ref(id: u32) -> Vec<u8> {
    let e = path_elem(id);
    let mut v = vec![e.len() as u8];
    v.extend(e);
    v
}

/// Inverse of [`id_ref`] (also reads `01 83`, a len-int BaseCraft wrote
/// for ids from 128 on before).
pub fn read_id_ref(b: &[u8]) -> Option<u32> {
    let (n, rest) = b.split_first()?;
    crate::path_int(rest.get(..*n as usize)?)
}

/// FileMaker's length-prefixed integer: `01 28` = 40, `02 01 2C` = 300.
pub fn len_int(n: u64) -> Vec<u8> {
    let b = n.to_be_bytes();
    let skip = b.iter().take_while(|x| **x == 0).count().min(7);
    let mut out = vec![(8 - skip) as u8];
    out.extend_from_slice(&b[skip..]);
    out
}

/// Inverse of [`len_int`].
pub fn read_len_int(b: &[u8]) -> Option<u64> {
    let (n, rest) = b.split_first()?;
    let v = rest.get(..*n as usize)?;
    Some(v.iter().fold(0, |a, x| (a << 8) | *x as u64))
}

/// Text as FileMaker stores it: SCSU, XOR-ed with 0x5A
/// (`fmstore::text::encode_text`, STO-04 §2.3). Except a text of one
/// character that fmstore writes in Unicode mode (`0F hi lo`): FileMaker
/// quotes it (`0E hi lo`, SQU), as the templates' `姓`, `名`, `市`, `성`
/// show (the spec has no such case).
pub fn encode_text(s: &str) -> Vec<u8> {
    let mut units = s.encode_utf16();
    if let (Some(u), None) = (units.next(), units.next())
        && fmstore::text::scsu_encode(s).first() == Some(&0x0F)
    {
        let [hi, lo] = u.to_be_bytes();
        return vec![0x0E ^ XOR, hi ^ XOR, lo ^ XOR];
    }
    fmstore::text::encode_text(s)
}

/// A Kv item whose key is spelled `key` (1, 2 or 3 bytes: ops 01–07,
/// 09–0F, 10–17).
pub fn kv_raw(key: &[u8], data: &[u8]) -> Vec<u8> {
    let n = data.len();
    let (fixed, short, long) = match key.len() {
        1 => (0x01, 0x06, 0x07),
        2 => (0x09, 0x0E, 0x0F),
        _ => (0x11, 0x16, 0x17),
    };
    let three = key.len() == 3;
    let op = match n {
        0 if three => Some(0x10),
        1 => Some(fixed),
        2 | 4 | 6 | 8 => Some(fixed + (n / 2) as u8),
        _ => None,
    };
    let mut out = Vec::with_capacity(n + 6);
    match op {
        Some(op) => {
            out.push(op);
            out.extend_from_slice(key);
        }
        // `0E FF` reads as a 6-byte data chunk: such keys take the long form.
        None if n <= 255 && key.first() != Some(&0xFF) => {
            out.push(short);
            out.extend_from_slice(key);
            out.push(n as u8);
        }
        None => {
            out.push(long);
            out.extend_from_slice(key);
            out.extend_from_slice(&(n as u16).to_be_bytes());
        }
    }
    out.extend_from_slice(data);
    out
}

/// Key bytes of an item read from a file, if it is a Kv with an integer
/// key (`00 k` included).
pub(crate) fn item_raw_key(item: &[u8]) -> Option<&[u8]> {
    match item.first()? {
        0x0E if item.get(1) == Some(&0xFF) => None,
        0x00..=0x07 => item.get(1..2),
        0x09..=0x0F => item.get(1..3),
        0x10..=0x17 => item.get(1..4),
        _ => None,
    }
}

/// Entries storing `value` at value key `key` ([`schema::rep_key`]: a field
/// id, or one of its repetitions) of the record at path `rec`, in the
/// three forms of STO-04 §2.4 (`fmstore::text::store_text`): direct when
/// the stored text has one byte per UTF-16 unit and at most 1000 bytes,
/// else a node `[rec].[key]` (marker, header under key 0, 1000-byte
/// slices, `fmstore::stream::slice_value`).
pub fn value_entries(rec: &[Vec<u8>], key: u32, value: &str) -> Vec<Entry> {
    use fmstore::stream::{Event, SliceHeader, slice_value};
    use fmstore::text::DIRECT_MAX;
    let (field, rep) = schema::split_rep_key(key);
    let kb = schema::value_key_bytes(field, rep);
    let b = encode_text(value);
    let chars = value.encode_utf16().count();
    if b.len() == chars && b.len() <= DIRECT_MAX {
        return vec![Entry {
            path: rec.to_vec(),
            item: kv_raw(&kb, &b),
        }];
    }
    let chars = chars as u32;
    let form = match b.len() <= fmstore::stream::SLICE_LEN {
        true => SliceHeader::ShortText { chars },
        false => SliceHeader::Text { chars },
    };
    let mut path = rec.to_vec();
    path.push(kb);
    let mut out = vec![Entry {
        path: path.clone(),
        item: vec![0x80],
    }];
    // A text too long for 2-byte slice keys (32 GB) is not stored.
    for ev in slice_value(&b, form).unwrap_or_default() {
        if let Event::Value { key, value, .. } = ev {
            out.push(Entry {
                path: path.clone(),
                item: kv_raw(&key, &value),
            });
        }
    }
    out
}

/// The entries of a table's record-id set `[T].[13]` at `p13` (REC-01
/// v1.2 §2.3): single-identifier entries and pieces of at most 124 words.
pub fn id_set_entries(
    p13: &[Vec<u8>],
    set: &fmstore::postings::RecordSet,
) -> Result<Vec<Entry>, Error> {
    fmstore::postings::set_items(set)
        .into_iter()
        .map(|(key, value)| {
            let ev = fmstore::stream::Event::Value {
                key,
                value,
                flags: 0,
            };
            let item = fmstore::stream::encode(&[ev]).map_err(|_| Error::TooLarge {
                path: p13.to_vec(),
                len: 0,
            })?;
            Ok(Entry {
                path: p13.to_vec(),
                item,
            })
        })
        .collect()
}

/// The entries of the record-id set at `p13` (`[T].[13]`) in `file`;
/// `None` when an entry is not REC-01's (the writer then lays the set out
/// afresh).
pub fn read_record_set(
    file: &[u8],
    p13: &[Vec<u8>],
) -> Result<Option<fmstore::postings::RecordSet>, Error> {
    let items = fmstore::tree::scan_under(file, p13)?;
    let values = items
        .iter()
        .filter(|(k, _)| k.kind == fmstore::tree::ItemKind::Value && k.full.len() == p13.len() + 1);
    Ok(fmstore::postings::parse_set(
        values.map(|(k, v)| (&k.full[p13.len()], v)),
    ))
}

/// The record ids of one chunk of a record set: a 1-byte single id, or a
/// bitmap under key 0. [`read_ids`] reads a whole set.
pub fn read_id_set(c: &crate::Chunk) -> BTreeSet<u32> {
    match c {
        crate::Chunk::Data([id]) => BTreeSet::from([*id as u32]),
        crate::Chunk::Kv { key: 0, data } => fmstore::index::bitmap_ids(0, data)
            .unwrap_or_default()
            .into_iter()
            .collect(),
        _ => BTreeSet::new(),
    }
}

/// The record ids of the set at `p13` (`[T].[13]`), the union of its
/// entries whatever their keys.
pub fn read_ids(file: &[u8], p13: &[Vec<u8>]) -> Result<BTreeSet<u32>, Error> {
    Ok(read_record_set(file, p13)?
        .map(|s| fmstore::postings::set_ids(&s))
        .unwrap_or_default())
}

/// The last record id assigned, as `[T]` key 0 holds it (REC-01 v1.2
/// §2.2.1): a length byte, then the key number (`01 7F`, `02 8000`,
/// `03 C00000`).
pub fn counter_value(n: u32) -> Vec<u8> {
    fmstore::tables::id_value(n).unwrap_or_else(|| len_int(u64::from(n)))
}

/// Inverse of [`counter_value`]; also reads the length-prefixed integer
/// BaseCraft wrote before (`01 80` for 128, `02 01 2C` for 300) where it
/// is no key number.
pub fn read_counter(v: &[u8]) -> Option<u32> {
    fmstore::tables::parse_id_value(v).or_else(|| u32::try_from(read_len_int(v)?).ok())
}

/// Highest record id a table has ever used (`[T]` key 0; FileMaker never
/// reuses ids of deleted records), 0 if none.
pub fn last_record_id(file: &File, table: u32) -> Result<u32, Error> {
    // Looked up (STO-03b §2.6) rather than read with the records.
    if let Ok(Some(v)) = fmstore::tree::lookup(file.bytes(), &[path_elem(table)], &[0]) {
        return Ok(read_counter(&v).unwrap_or(0));
    }
    let mut out = 0;
    file.walk_table(table, |path, c| {
        if let (Some([t]), crate::Chunk::Kv { key: 0, data }) = (int_path(path).as_deref(), c)
            && *t == table
        {
            out = read_counter(data).unwrap_or(0);
        }
    })?;
    Ok(out)
}

fn kv(path: Vec<Vec<u8>>, key: u32, data: Vec<u8>) -> Entry {
    Entry {
        path,
        item: write::encode(&Item::Kv { key, data }),
    }
}

/// Key of an item read back as an integer (1-byte or path-int spelling).
fn item_int_key(item: &[u8]) -> Option<u32> {
    match item.first()? {
        0x00..=0x07 => item.get(1).map(|k| *k as u32),
        0x08..=0x0F => crate::path_int(item.get(1..3)?),
        _ => None,
    }
}

/// Rebuilds `file` with the given records for some of its tables (table id
/// → all its records). Records whose values are unchanged keep their exact
/// bytes; changed and new ones are re-encoded, deleted ones removed. Also
/// updated: the record-id set `[T].[13]`, the last record id `[T]` key 0,
/// and the table's change counter (`[3].[16].[5].[T]` key 251). Every
/// index of an edited table is rebuilt by
/// [`fmstore::index::rebuild_indexes`] (REC-05), or dropped with its flags
/// cleared when a value has no key (REC-03b): FileMaker trusts a stored
/// index, so it is never left stale. Each edited record's modification
/// count (record key 252) goes up by one, as for one commit.
pub fn save_records(file: &File, data: &BTreeMap<u32, Records>) -> Result<Vec<u8>, Error> {
    save_records_counted(file, data, &BTreeMap::new())
}

/// [`save_records`] with the modification counts the caller kept (table
/// id → record id → `Get ( RecordModificationCount )`, commits since the
/// record was created). An edited record gets at least its previous count
/// plus one (a save is at least one commit); a new record gets its count,
/// none when 0 (FileMaker writes key 252 from the first commit after the
/// one that created the record).
pub fn save_records_counted(
    file: &File,
    data: &BTreeMap<u32, Records>,
    counts: &BTreeMap<u32, BTreeMap<u32, u32>>,
) -> Result<Vec<u8>, Error> {
    save_records_in(file, data, counts, true)
}

/// [`save_records_counted`], in place when `in_place` allows it.
fn save_records_in(
    file: &File,
    data: &BTreeMap<u32, Records>,
    counts: &BTreeMap<u32, BTreeMap<u32, u32>>,
    in_place: bool,
) -> Result<Vec<u8>, Error> {
    let tables = schema::tables(file)?;
    let mut edits = Vec::new();
    for (&t, new) in data {
        let Some(table) = tables.iter().find(|x| x.id == t) else {
            continue;
        };
        let old = schema::records(file, table)?;
        // Empty values are not stored.
        let new: Records = new
            .iter()
            .map(|(r, v)| {
                let v = v.iter().filter(|(_, s)| !s.is_empty());
                (*r, v.map(|(f, s)| (*f, s.clone())).collect())
            })
            .collect();
        let records: BTreeMap<u32, Option<Values>> = old
            .keys()
            .chain(new.keys())
            .copied()
            .filter(|r| old.get(r) != new.get(r))
            .map(|r| (r, new.get(&r).cloned()))
            .collect();
        if records.is_empty() {
            continue;
        }
        edits.push(TableEdit {
            table,
            before: old.keys().copied().collect(),
            after: new.keys().copied().collect(),
            records,
        });
    }
    save_edits(file, &edits, counts, in_place)
}

/// A record's stored values: value key ([`schema::rep_key`]) → text.
pub type Values = BTreeMap<u32, String>;

/// One table's change for [`save_record_changes`]: every record id it has
/// afterwards, and the changed records (new values, `None` if deleted).
pub type TableChange = (BTreeSet<u32>, BTreeMap<u32, Option<Values>>);

/// The records of one table to write: the changed ones (new values,
/// `None` when deleted) and the table's record ids before and after.
struct TableEdit<'a> {
    table: &'a schema::Table,
    before: BTreeSet<u32>,
    after: BTreeSet<u32>,
    records: BTreeMap<u32, Option<Values>>,
}

/// [`save_records_counted`] for a caller that knows which records
/// changed: per table id, the changed records' new values (`None` for a
/// deleted record; empty values are not stored) and every record id the
/// table has afterwards. Records it lists unchanged are written again.
pub fn save_record_changes(
    file: &File,
    changes: &BTreeMap<u32, TableChange>,
    counts: &BTreeMap<u32, BTreeMap<u32, u32>>,
) -> Result<Vec<u8>, Error> {
    let tables = schema::tables(file)?;
    let mut edits = Vec::new();
    for (t, (after, records)) in changes {
        let Some(table) = tables.iter().find(|x| x.id == *t) else {
            continue;
        };
        if records.is_empty() {
            continue;
        }
        let tp = path_elem(*t);
        let mut before: BTreeSet<u32> = after
            .difference(&records.keys().copied().collect())
            .copied()
            .collect();
        for r in records.keys() {
            let rec = [tp.clone(), vec![5], path_elem(*r)];
            if !fmstore::tree::scan_under(file.bytes(), &rec)
                .map_err(|e| Error::Index(e.into()))?
                .is_empty()
            {
                before.insert(*r);
            }
        }
        let records = records
            .iter()
            .map(|(r, v)| {
                let v = v.as_ref().map(|v| {
                    v.iter()
                        .filter(|(_, s)| !s.is_empty())
                        .map(|(f, s)| (*f, s.clone()))
                        .collect()
                });
                (*r, v)
            })
            .collect();
        edits.push(TableEdit {
            table,
            before,
            after: after.clone(),
            records,
        });
    }
    save_edits(file, &edits, counts, true)
}

/// Writes `edits` in place ([`save_in_place`]), or else rewrites the
/// whole file.
fn save_edits(
    file: &File,
    edits: &[TableEdit],
    counts: &BTreeMap<u32, BTreeMap<u32, u32>>,
    in_place: bool,
) -> Result<Vec<u8>, Error> {
    if edits.is_empty() {
        return Ok(file.bytes().to_vec());
    }
    if in_place && let Some(out) = save_in_place(file, edits, counts) {
        return Ok(out);
    }
    let mut old_sets: BTreeMap<u32, Option<fmstore::postings::RecordSet>> = BTreeMap::new();
    for e in edits {
        let p13 = [path_elem(e.table.id), vec![13]];
        old_sets.insert(e.table.id, read_record_set(file.bytes(), &p13)?);
    }
    let mut entries = write::entries_to_rewrite(file)?;
    let mut touched = Vec::new();
    for e in edits {
        let (t, table) = (e.table.id, e.table);
        touched.push(t);
        let changed: BTreeSet<u32> = e.records.keys().copied().collect();
        let new = |r: &u32| e.records.get(r).and_then(Option::as_ref);
        let last = last_record_id(file, t)?.max(e.after.last().copied().unwrap_or(0));
        let old_counts = schema::modification_counts(file, t)?;
        let given = counts.get(&t);
        let tp = path_elem(t);
        // Drop what is regenerated; keep other non-field keys of edited
        // records (key 252, the modification count, is written below).
        let mut kept_meta: BTreeMap<u32, Vec<Entry>> = BTreeMap::new();
        entries.retain(|e| {
            // Compare spelled elements: a TO reference `D0 00 02` also reads as 130.
            let int = |i: usize| e.path.get(i).and_then(|x| crate::path_int(x));
            let key = item_int_key(&e.item);
            let value_key = item_raw_key(&e.item).and_then(|k| schema::value_key(k, table));
            if e.path.first() == Some(&tp) {
                return match (e.path.len(), int(1)) {
                    // [T] key 0: last record id.
                    (1, _) => key != Some(0),
                    // [T].[5].[R]…: a changed record.
                    (3.., Some(5))
                        if let Some(r) = e
                            .path
                            .get(2)
                            .and_then(|x| key_int(x))
                            .filter(|r| changed.contains(r)) =>
                    {
                        let meta = e.path.len() == 3
                            && key.is_some_and(|k| k != 252)
                            && value_key.is_none();
                        if meta && new(&r).is_some() {
                            kept_meta.entry(r).or_default().push(e.clone());
                        }
                        false
                    }
                    // [T].[13]: record-id set, rewritten below.
                    (2, Some(13)) => false,
                    _ => true,
                };
            }
            let counter = e.path.len() == 4
                && e.path[..3] == [[3], [16], [5]]
                && e.path[3] == tp
                && key == Some(251);
            !counter
        });
        // Change counter and last record id.
        let counter = table_counter(file, t)?.wrapping_add(1);
        entries.push(kv(
            [3, 16, 5]
                .iter()
                .map(|x| vec![*x])
                .chain([tp.clone()])
                .collect(),
            251,
            counter.to_be_bytes().to_vec(),
        ));
        entries.push(kv(vec![tp.clone()], 0, counter_value(last)));
        if !entries
            .iter()
            .any(|e| e.path == [tp.clone()] && e.item == [0x80])
        {
            entries.push(Entry {
                path: vec![tp.clone()],
                item: vec![0x80],
            });
        }
        // Record-id set: the file's entries edited (REC-01 v1.2 §2.3).
        let p13 = vec![tp.clone(), vec![13]];
        let set = fmstore::postings::edit_set(old_sets.remove(&t).flatten(), &e.after);
        entries.push(Entry {
            path: p13.clone(),
            item: vec![0x80],
        });
        entries.extend(id_set_entries(&p13, &set)?);
        // Changed and new records. The records node [T].[5] must exist:
        // FileMaker, finding it missing when it adds a record, starts it
        // afresh and loses the records under it.
        let p5 = vec![tp.clone(), vec![5]];
        if !e.after.is_empty() && !entries.iter().any(|e| e.path == p5 && e.item == [0x80]) {
            entries.push(Entry {
                path: p5,
                item: vec![0x80],
            });
        }
        for r in &changed {
            let Some(values) = new(r) else { continue };
            let rec = vec![tp.clone(), vec![5], path_elem(*r)];
            entries.push(Entry {
                path: rec.clone(),
                item: vec![0x80],
            });
            for (f, v) in values {
                if !v.is_empty() {
                    entries.extend(value_entries(&rec, *f, v));
                }
            }
            entries.extend(kept_meta.remove(r).unwrap_or_default());
            let kept = given.and_then(|c| c.get(r)).copied().unwrap_or(0);
            let count = if e.before.contains(r) {
                kept.max(old_counts.get(r).copied().unwrap_or(0) + 1)
            } else {
                kept
            };
            if count > 0 {
                entries.push(kv(rec.clone(), 252, len_int(count as u64)));
            }
        }
    }
    write::sort(&mut entries);
    let mut out = write::build(&file.bytes()[..crate::SECTOR], &entries)?;
    // Indexes: rebuilt by fmstore (REC-05 §2.4), or dropped with their
    // flags cleared when a value has no key (REC-03b §2.2).
    for t in touched {
        // Whether the table has an index, read without its records:
        // reading a large file's every item costs seconds.
        let file = File::from_bytes(out.clone())?;
        let sub = file.subset(|a, b| a == 3 || (a == t && matches!(b, Some(1 | 3))))?;
        if fmstore::index::has_indexes(sub.bytes(), t).map_err(Error::Index)? {
            fmstore::index::rebuild_indexes(&mut out, t, fmstore::update::Layout::default())
                .map_err(Error::Index)?;
        }
    }
    Ok(out)
}

/// [`save_edits`] as FileMaker writes a commit (STO-03c §2.4): only the
/// items that change, in the leaves that hold them
/// ([`fmstore::update::apply`]), then each edited table's indexes for the
/// edited records only ([`fmstore::index::update_indexes`]). The same
/// items as the rewrite, read back. `None` when the file does not allow
/// it (a record spelled otherwise, an index `fmstore` refuses …): the
/// caller rewrites the whole file.
fn save_in_place(
    file: &File,
    edits: &[TableEdit],
    counts: &BTreeMap<u32, BTreeMap<u32, u32>>,
) -> Option<Vec<u8>> {
    use fmstore::tree::{ItemKey, lookup, scan_under};
    use fmstore::update::{Changes, Layout, apply};
    let b = file.bytes();
    let mut ch = Changes::new();
    let put = |e: &Entry, ch: &mut Changes| -> Option<()> {
        let (k, v) = entry_item(e)?;
        ch.insert(k, Some(v));
        Some(())
    };
    for e in edits {
        let (t, table) = (e.table.id, e.table);
        let tp = path_elem(t);
        let given = counts.get(&t);
        for (r, new) in &e.records {
            let rec = vec![tp.clone(), vec![5], path_elem(*r)];
            let old = scan_under(b, &rec).ok()?;
            // A record the reader found but not under this spelling.
            if old.is_empty() == e.before.contains(r) {
                return None;
            }
            let mut count = 0;
            for (k, v) in old {
                let key = (k.kind == fmstore::tree::ItemKind::Value && k.full.len() == 4)
                    .then(|| k.full[3].as_slice());
                let int = key.and_then(|k| match k {
                    [x] => Some(u32::from(*x)),
                    [_, _] => crate::path_int(k),
                    _ => None,
                });
                if int == Some(252) {
                    count = read_len_int(&v).unwrap_or(0) as u32;
                }
                // Other non-field keys of an edited record stay.
                let meta = int.is_some_and(|k| k != 252)
                    && key.and_then(|k| schema::value_key(k, table)).is_none();
                if !(meta && new.is_some()) {
                    ch.insert(k, None);
                }
            }
            let Some(values) = new else { continue };
            put(
                &Entry {
                    path: rec.clone(),
                    item: vec![0x80],
                },
                &mut ch,
            )?;
            for (f, v) in values.iter().filter(|(_, v)| !v.is_empty()) {
                for x in value_entries(&rec, *f, v) {
                    put(&x, &mut ch)?;
                }
            }
            let kept = given.and_then(|c| c.get(r)).copied().unwrap_or(0);
            let count = match e.before.contains(r) {
                true => kept.max(count + 1),
                false => kept,
            };
            if count > 0 {
                put(&kv(rec, 252, len_int(count as u64)), &mut ch)?;
            }
        }
        // Change counter, last record id, the table's and records' nodes.
        let cp: Vec<Vec<u8>> = vec![vec![3], vec![16], vec![5], tp.clone()];
        let counter = match lookup(b, &cp, &[251]).ok()? {
            Some(v) if v.len() == 4 => u32::from_be_bytes([v[0], v[1], v[2], v[3]]),
            _ => 0,
        };
        put(
            &kv(cp, 251, counter.wrapping_add(1).to_be_bytes().to_vec()),
            &mut ch,
        )?;
        let last = lookup(b, std::slice::from_ref(&tp), &[0]).ok()?;
        let last = last.and_then(|v| read_counter(&v)).unwrap_or(0);
        let last = last.max(e.after.last().copied().unwrap_or(0));
        put(&kv(vec![tp.clone()], 0, counter_value(last)), &mut ch)?;
        ch.insert(ItemKey::marker(vec![tp.clone()]), Some(Vec::new()));
        if !e.after.is_empty() {
            ch.insert(ItemKey::marker(vec![tp.clone(), vec![5]]), Some(Vec::new()));
        }
        // Record-id set, when the ids changed: the file's entries edited
        // (REC-01 v1.2 §2.3), only the entries that change written.
        if e.before != e.after {
            let p13 = vec![tp.clone(), vec![13]];
            let old = read_record_set(b, &p13).ok()?;
            let set = fmstore::postings::edit_set(old.clone(), &e.after);
            let old_items = old
                .map(|o| fmstore::postings::set_items(&o))
                .unwrap_or_default();
            let new_items = fmstore::postings::set_items(&set);
            for (k, _) in scan_under(b, &p13).ok()? {
                let entry = k.full.get(2).cloned();
                let kept = entry.is_some_and(|x| new_items.iter().any(|(k2, _)| *k2 == x));
                if k.kind == fmstore::tree::ItemKind::Value && k.full.len() == 3 && !kept {
                    ch.insert(k, None);
                }
            }
            ch.insert(ItemKey::marker(p13.clone()), Some(Vec::new()));
            for (k, v) in new_items {
                if !old_items.contains(&(k.clone(), v.clone())) {
                    let mut full = p13.clone();
                    full.push(k);
                    ch.insert(ItemKey::value(full), Some(v));
                }
            }
        }
    }
    let mut out = b.to_vec();
    apply(&mut out, &ch, Layout::default()).ok()?;
    for e in edits {
        let ids = e.records.keys().copied().collect();
        fmstore::index::update_indexes(&mut out, e.table.id, &ids, Layout::default()).ok()?;
    }
    Some(out)
}

/// The leaf item an entry of this writer encodes (its key spelled as in
/// the entry): a marker, or one value.
fn entry_item(e: &Entry) -> Option<(fmstore::tree::ItemKey, Vec<u8>)> {
    use fmstore::stream::Event;
    use fmstore::tree::ItemKey;
    if e.item == [0x80] {
        return Some((ItemKey::marker(e.path.clone()), Vec::new()));
    }
    match fmstore::stream::decode(&e.item).ok()?.as_slice() {
        [i] => match &i.event {
            Event::Value { key, value, .. } => {
                let mut full = e.path.clone();
                full.push(key.clone());
                Some((ItemKey::value(full), value.clone()))
            }
            _ => None,
        },
        _ => None,
    }
}

/// Rebuilds `file` with new values of global fields (table id → value key
/// → text) for the tables given: `[T].[8]` is written like a record's
/// values (FORMAT.md §13, "Global fields"); empty values are not stored.
/// Tables whose globals are unchanged keep their bytes.
pub fn save_globals(
    file: &File,
    data: &BTreeMap<u32, BTreeMap<u32, String>>,
) -> Result<Vec<u8>, Error> {
    let tables = schema::tables(file)?;
    // Read once a table's globals have changed (seconds on a large file).
    let mut entries = None;
    let mut changed = false;
    for (&t, new) in data {
        let Some(table) = tables.iter().find(|x| x.id == t) else {
            continue;
        };
        let new: BTreeMap<u32, String> = new
            .iter()
            .filter(|(_, v)| !v.is_empty())
            .map(|(k, v)| (*k, v.clone()))
            .collect();
        if schema::globals(file, table)? == new {
            continue;
        }
        changed = true;
        if entries.is_none() {
            entries = Some(write::entries_to_rewrite(file)?);
        }
        let Some(entries) = entries.as_mut() else {
            continue;
        };
        let node = vec![path_elem(t), vec![8]];
        entries.retain(|e| !e.path.starts_with(&node));
        if !new.is_empty() {
            entries.push(Entry {
                path: node.clone(),
                item: vec![0x80],
            });
        }
        for (k, v) in &new {
            entries.extend(value_entries(&node, *k, v));
        }
    }
    let Some(mut entries) = entries.filter(|_| changed) else {
        return Ok(file.bytes().to_vec());
    };
    write::sort(&mut entries);
    write::build(&file.bytes()[..crate::SECTOR], &entries)
}

/// `[3].[16].[5].[T]` key 251: incremented by FileMaker whenever the
/// table's records change (once per transaction).
fn table_counter(file: &File, table: u32) -> Result<u32, Error> {
    let mut out = 0;
    file.walk_where(
        |a, b| a == 3 && b == Some(16),
        |path, c| {
            if let (Some([3, 16, 5, t]), crate::Chunk::Kv { key: 251, data }) =
                (int_path(path).as_deref(), c)
                && *t == table
                && data.len() == 4
            {
                out = u32::from_be_bytes([data[0], data[1], data[2], data[3]]);
            }
        },
    )?;
    Ok(out)
}

/// Keys (key, value) copied from a prototype object node.
type NodeKeys = Vec<(u32, Vec<u8>)>;

/// Integer path of an entry, `None` if an element is not an integer.
pub(crate) fn ipath(e: &Entry) -> Option<Vec<u32>> {
    e.path.iter().map(|p| crate::path_int(p)).collect()
}

/// (key, value) of a Kv entry; `00 k` (key k, empty value) included.
pub(crate) fn entry_kv(e: &Entry) -> Option<(u32, Vec<u8>)> {
    match crate::chunk::parse(&e.item).ok()?.first()? {
        crate::Chunk::Kv { key, data } => Some((*key, data.to_vec())),
        crate::Chunk::Data([k]) if e.item.first() == Some(&0) => Some((*k as u32, Vec::new())),
        _ => None,
    }
}

pub(crate) fn spelled(p: &[u32]) -> Vec<Vec<u8>> {
    let node = p.len() > 5 && p[..2] == [4, 5] && p[3] == 5;
    p.iter()
        .enumerate()
        .map(|(i, x)| match *x {
            x if !node || i < 5 || x < 0x80 => path_elem(x),
            // Sub-nodes of a layout object node, as FileMaker spells them:
            // `.[138]` conditions and `.[141]` hide condition in one byte,
            // indexed slots (conditions `128 + i`, a web viewer's `128`)
            // as `00 i`.
            x @ (138 | 141) if i == 5 => vec![x as u8],
            // A text's style runs `.[1].[255]` (FileMaker Pro 26's files).
            255 if i == 6 && p[5] == 1 => vec![0xFF],
            x => {
                let v = x - 0x80;
                vec![(v >> 8) as u8 & 0x7F, v as u8]
            }
        })
        .collect()
}

/// A Kv entry, `00 k` for an empty value as FileMaker writes it.
pub(crate) fn kv_entry(path: &[u32], key: u32, data: Vec<u8>) -> Entry {
    if data.is_empty() && key < 0x100 {
        return Entry {
            path: spelled(path),
            item: vec![0x00, key as u8],
        };
    }
    kv(spelled(path), key, data)
}

/// A text object's text (FORMAT.md §10): node key 1, or the `.[1]` node
/// when it holds merge references or style runs: key 0 = byte length,
/// character count and 4 (+ 1 with character runs, + 2 with paragraph
/// runs), key 1 = the text, `.[1].[255]` = the runs.
fn text_entries(node: &[u32], t: &str, runs: &[(u32, Vec<u8>)]) -> Vec<Entry> {
    let enc = encode_text(t);
    if runs.is_empty() && !t.contains('\u{1}') {
        return vec![kv_entry(node, 1, enc)];
    }
    let p: Vec<u32> = node.iter().copied().chain([1]).collect();
    let flags = 4 + runs.iter().map(|r| r.0).sum::<u32>();
    let k0 = [enc.len() as u32, t.encode_utf16().count() as u32, flags]
        .iter()
        .flat_map(|x| x.to_be_bytes())
        .collect();
    let mut out = vec![marker(&p), kv_entry(&p, 0, k0), kv_entry(&p, 1, enc)];
    if !runs.is_empty() {
        let q: Vec<u32> = p.iter().copied().chain([255]).collect();
        out.push(marker(&q));
        out.extend(runs.iter().map(|(k, v)| kv_entry(&q, *k, v.clone())));
    }
    out
}

pub(crate) fn marker(path: &[u32]) -> Entry {
    Entry {
        path: spelled(path),
        item: vec![0x80],
    }
}

/// Calculation token stream of a text literal: `13 len text 00` (length in
/// UTF-16 units, text XOR-ed SCSU), as in button labels.
pub fn text_literal_tokens(s: &str) -> Vec<u8> {
    let units = s.encode_utf16().count().min(255) as u8;
    let mut out = vec![0x13, units];
    out.extend(encode_text(s));
    out.push(0);
    out
}

/// A random version-4 UUID for a new object (keys 216/217).
pub(crate) fn fresh_uuid(seed: u64) -> Vec<u8> {
    use std::hash::{BuildHasher, Hasher};
    static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let state = std::collections::hash_map::RandomState::new();
    let mut out = Vec::new();
    for half in 0..2u64 {
        let mut h = state.build_hasher();
        h.write_u64(seed);
        h.write_u64(n);
        h.write_u64(half);
        out.extend_from_slice(&h.finish().to_be_bytes());
    }
    out[6] = (out[6] & 0x0F) | 0x40;
    out[8] = (out[8] & 0x3F) | 0x80;
    out
}

/// Object id referenced by a layout index value `00 len 01 id …`
/// (spatial index `[L].[10]`, tab order `[L].[21]`).
pub(crate) fn index_ref(v: &[u8]) -> Option<u32> {
    let n = *v.get(1)? as usize;
    match v.get(2..2 + n)? {
        [1 | 2, rest @ ..] => crate::path_int(rest),
        _ => None,
    }
}

/// The object list blob of layout `l`: key 7 of `[4].[5].[l]`, or keys 1…n
/// of `[4].[5].[l].[7]`.
fn object_blob(entries: &[Entry], l: u32) -> Vec<u8> {
    let mut parts: BTreeMap<u32, Vec<u8>> = BTreeMap::new();
    for e in entries {
        match (ipath(e).as_deref(), entry_kv(e)) {
            (Some([4, 5, x]), Some((7, d))) if *x == l => {
                parts.insert(0, d);
            }
            (Some([4, 5, x, 7]), Some((k, d))) if *x == l && k >= 1 => {
                parts.insert(k, d);
            }
            _ => {}
        }
    }
    parts.into_values().flatten().collect()
}

/// Sub-nodes of an object node holding calculations (label, tooltip, hide
/// condition, placeholder, portal filter, web address) or conditional
/// formats (138).
const NODE_CALCS: [u32; 7] = [2, 3, 6, 37, 128, 138, 141];

#[derive(PartialEq)]
enum NodeCalc<'a> {
    Calc(Option<&'a Vec<u8>>),
    Conditions(&'a [crate::layouts::Condition]),
}

/// What sub-node `sub` of object `o`'s node holds, `None` when the writer
/// does not own it (a tab panel's label, a chart's calculations…).
fn node_calc(o: &crate::layouts::LayoutObject, sub: u32) -> Option<NodeCalc<'_>> {
    use crate::layouts::{WEB_VIEWER, kind};
    Some(match sub {
        2 if o.kind != kind::TAB_PANEL => NodeCalc::Calc(o.label.as_ref()),
        3 => NodeCalc::Calc(o.tooltip.as_ref()),
        141 => NodeCalc::Calc(o.hide.as_ref()),
        6 => NodeCalc::Calc(o.placeholder.as_ref()),
        37 if o.portal.is_some() => NodeCalc::Calc(o.portal_filter.as_ref()),
        128 if o.external.is_some_and(|e| e.0 == WEB_VIEWER) => NodeCalc::Calc(o.url.as_ref()),
        138 => NodeCalc::Conditions(&o.conditions),
        _ => return None,
    })
}

/// A button's step parameter tree `[obj].[17]` as written (LAY-02 §2.5:
/// the script parameter at `.[17].[128].[5]`), its typed parameters
/// synced first ([`crate::scripts::Step::sync`]); `None` when empty.
fn button_params(o: &crate::layouts::LayoutObject) -> Option<crate::scripts::RawParams> {
    let mut s = o.button.clone()?;
    s.sync();
    Some(s.raw_params).filter(|p| !p.kv.is_empty() || !p.long.is_empty())
}

/// Entries of a calculation node: (object, sub-path, token stream).
type CalcEntries<'a> = dyn Fn(u64, &[u32], &[u8]) -> Vec<Entry> + 'a;

/// Node entries of an object's conditional formats: `.[138]` key 4 = count,
/// `.[138].[128 + i]`: key 1 / 6 = compared values (text), key 13 =
/// format and operator, `.[5]` = formula.
fn condition_entries(
    l: u32,
    o: &crate::layouts::LayoutObject,
    calc: &CalcEntries<'_>,
) -> Vec<Entry> {
    let base = [4, 5, l, 5, o.id as u32, 138];
    if o.conditions.is_empty() {
        return Vec::new();
    }
    let mut out = vec![
        marker(&base),
        kv_entry(&base, 4, (o.conditions.len() as u16).to_be_bytes().to_vec()),
    ];
    for (i, c) in o.conditions.iter().enumerate() {
        let i = 128 + i as u32;
        let p = [4, 5, l, 5, o.id as u32, 138, i];
        out.push(marker(&p));
        out.push(kv_entry(&p, 1, encode_text(&c.value1)));
        out.push(kv_entry(&p, 6, encode_text(&c.value2)));
        out.push(kv_entry(&p, 13, c.format.clone()));
        if let Some(t) = &c.calc {
            out.extend(calc(o.id, &[138, i, 5], t));
        }
    }
    out
}

/// Kinds that FileMaker lists in a layout's spatial index `[L].[10]`
/// (fields, buttons, tab controls, button bars; not text or shapes).
fn indexed_kind(kind: u64) -> bool {
    matches!(kind, 1 | 10 | 11 | 13 | 14 | 16 | 18)
}

/// [`save_layouts`] after the button icons the layouts use are added to
/// the file's icon library from `pictures` ([`crate::containers::save_icons`]);
/// an icon the library numbered otherwise is renumbered in the objects.
pub fn save_layouts_with_icons(
    file: &File,
    layouts: &[crate::layouts::Layout],
    pictures: &BTreeMap<u32, crate::containers::Stored>,
) -> Result<Vec<u8>, Error> {
    let icon = |o: &crate::layouts::LayoutObject| o.icon.map(|i| i.picture);
    let used: BTreeSet<u32> = layouts
        .iter()
        .flat_map(|l| l.objects.iter().filter_map(icon))
        .collect();
    let (bytes, renumbered) =
        crate::containers::save_icons(file.bytes().to_vec(), pictures, &used)?;
    let mut layouts = std::borrow::Cow::Borrowed(layouts);
    if !renumbered.is_empty() {
        for o in layouts.to_mut().iter_mut().flat_map(|l| &mut l.objects) {
            if let Some(i) = &mut o.icon
                && let Some(n) = renumbered.get(&i.picture)
            {
                i.picture = *n;
            }
        }
    }
    save_layouts(&File::from_bytes(bytes)?, &layouts)
}

/// Rebuilds `file` with edited layouts. Each layout of `layouts` that
/// differs from the file's is re-encoded: object list (patched messages,
/// new objects built on a prototype of the same kind, deleted ones
/// removed), per-object nodes `[4].[5].[L].[5].[obj]` (text, name, button
/// label, UUIDs), parts, name, table occurrence, width, the last object
/// id, and the object indexes `[L].[10]` and `[L].[21]`. Layouts not in
/// the file are skipped (writing new layouts is not supported yet).
pub fn save_layouts(file: &File, layouts: &[crate::layouts::Layout]) -> Result<Vec<u8>, Error> {
    use crate::layouts::{self as ly, LayoutObject};
    let old_all = ly::layouts(file)?;
    // Nothing to rewrite: the file as it is (a rebuild of a large file
    // costs seconds).
    if layouts.iter().all(|new| {
        old_all
            .iter()
            .find(|l| l.id == new.id)
            .is_none_or(|old| old == new)
    }) {
        return Ok(file.bytes().to_vec());
    }
    let mut entries = write::entries_to_rewrite(file)?;
    // Prototype per (kind, style type): object message and node keys 7, 13.
    let mut protos: BTreeMap<(u64, u32), (u32, u64, Vec<u8>)> = BTreeMap::new();
    for l in &old_all {
        let blob = object_blob(&entries, l.id);
        let Some(m) = crate::pb::Msg::parse(&blob) else {
            continue;
        };
        for o in m.msgs(2) {
            let ty = crate::theme::ObjectStyle::parse(o.bytes(5).unwrap_or_default()).object_type;
            let key = (o.uint(1).unwrap_or(0), ty);
            protos
                .entry(key)
                .or_insert_with(|| (l.id, o.uint(2).unwrap_or(0), o.encode()));
        }
    }
    let node_keys = |entries: &[Entry], l: u32, id: u64| -> Vec<(u32, Vec<u8>)> {
        entries
            .iter()
            .filter(|e| ipath(e).as_deref() == Some(&[4, 5, l, 5, id as u32]))
            .filter_map(entry_kv)
            // Key 13: field formatting (data formats); key 7, the tab
            // order position, is the object's own.
            .filter(|(k, _)| *k == 13)
            .collect()
    };
    let mut renamed = Vec::new();
    // Charts and buttons added or changed: (layout, new, old).
    let mut charts: Vec<(u32, &LayoutObject, Option<&LayoutObject>)> = Vec::new();
    let mut buttons: Vec<(u32, &LayoutObject)> = Vec::new();
    // Layouts given another theme (LAY-04).
    let mut themes: Vec<(u32, u32)> = Vec::new();
    for new in layouts {
        let Some(old) = old_all.iter().find(|l| l.id == new.id) else {
            continue;
        };
        if old == new {
            continue;
        }
        let l = new.id;
        let lp = [4, 5, l];
        let own_blob = object_blob(&entries, l);
        // Tab order [L].[21] as stored: key 128 + n → the n-th object.
        let tab_path = [4, 5, l, 21];
        let old_tabs: Vec<u64> = {
            let mut v: Vec<(u32, u64)> = entries
                .iter()
                .filter(|e| ipath(e).as_deref() == Some(&tab_path))
                .filter_map(entry_kv)
                .filter_map(|(k, d)| Some((k, index_ref(&d)? as u64)))
                .collect();
            v.sort_unstable();
            v.into_iter().map(|(_, id)| id).collect()
        };
        // Prototype: same kind and type, preferably on this layout.
        let proto_of = |o: &LayoutObject| -> Option<(u32, u64, Vec<u8>)> {
            let ty = crate::theme::ObjectStyle::parse(&o.style_raw).object_type;
            let same = old.objects.iter().find(|x| {
                x.kind == o.kind && crate::theme::ObjectStyle::parse(&x.style_raw).object_type == ty
            });
            if let Some(x) = same {
                let m = crate::pb::Msg::parse(&own_blob)?;
                let raw = m.msgs(2).find(|m| m.uint(2) == Some(x.id))?.encode();
                return Some((l, x.id, raw));
            }
            protos.get(&(o.kind, ty)).cloned()
        };
        let olds: BTreeMap<u64, &LayoutObject> = old.objects.iter().map(|o| (o.id, o)).collect();
        let news: BTreeMap<u64, &LayoutObject> = new.objects.iter().map(|o| (o.id, o)).collect();
        let deleted: BTreeSet<u64> = olds
            .keys()
            .filter(|i| !news.contains_key(i))
            .copied()
            .collect();
        let added: Vec<&LayoutObject> = new
            .objects
            .iter()
            .filter(|o| !olds.contains_key(&o.id))
            .collect();
        // Prototype message and node keys of each new object, read before
        // anything changes.
        let protos_of: BTreeMap<u64, (Vec<u8>, NodeKeys)> = added
            .iter()
            .filter_map(|o| {
                let (pl, pid, raw) = proto_of(o)?;
                Some((o.id, (raw, node_keys(&entries, pl, pid))))
            })
            .collect();
        let mut add: Vec<Entry> = Vec::new();

        // Object list.
        if old.objects != new.objects {
            let blob = &own_blob;
            let out = ly::encode_objects(blob, old, new, &|o| {
                protos_of.get(&o.id).map(|p| p.0.clone())
            });
            if out != *blob {
                entries.retain(|e| match (ipath(e).as_deref(), entry_kv(e)) {
                    (Some([4, 5, x]), Some((7, _))) => *x != l,
                    (Some([4, 5, x, 7, ..]), _) => *x != l,
                    _ => true,
                });
                if out.len() <= INLINE_MAX {
                    add.push(kv_entry(&lp, 7, out));
                } else {
                    let p = [4, 5, l, 7];
                    add.push(marker(&p));
                    add.push(kv_entry(&p, 0, (out.len() as u32).to_be_bytes().to_vec()));
                    for (i, c) in out.chunks(INLINE_MAX).enumerate() {
                        add.push(kv_entry(&p, i as u32 + 1, c.to_vec()));
                    }
                }
            }
        }

        // Per-object nodes: removed for deleted objects, rewritten keys for
        // edited ones, created for new ones.
        let node = |id: u64| [4, 5, l, 5, id as u32];
        entries.retain(|e| {
            let Some(p) = ipath(e) else { return true };
            if p.len() < 5 || p[..4] != [4, 5, l, 5] {
                return true;
            }
            let id = p[4] as u64;
            if deleted.contains(&id) {
                return false;
            }
            let (Some(o), Some(n)) = (olds.get(&id), news.get(&id)) else {
                return true;
            };
            let key = entry_kv(e).map(|x| x.0);
            match p.len() {
                5 => match key {
                    Some(1) => o.text == n.text,
                    Some(16) => o.name == n.name,
                    Some(13) => o.format == n.format,
                    Some(10) if n.portal.is_some() => o.portal_sort == n.portal_sort,
                    _ => true,
                },
                // Text with merge references or style runs.
                _ if p[5] == 1 => o.text == n.text && o.text_runs == n.text_runs,
                // Tab label calculation of a panel.
                _ if p[5] == 2 && n.kind == 12 => o.text == n.text,
                // A chart's calculations (two-byte sub-nodes) and
                // settings (`8B`): `fmstore::charts` rewrites them.
                _ if n.chart.is_some() && (e.path[5].len() == 2 || p[5] == 139) => true,
                // A button's step parameters, rewritten when they change.
                _ if p[5] == 17 => button_params(o) == button_params(n),
                _ => match node_calc(n, p[5]) {
                    Some(new_calc) => node_calc(o, p[5]) == Some(new_calc),
                    None => true,
                },
            }
        });
        let calc_entries = |id: u64, sub: &[u32], tokens: &[u8]| -> Vec<Entry> {
            let p: Vec<u32> = [4, 5, l, 5, id as u32].iter().chain(sub).copied().collect();
            let compiled = crate::calc::compiled(tokens).unwrap_or_else(|_| tokens.to_vec());
            // FileMaker marks every level of a sub-node (`.[128]` and
            // `.[128].[5]`); without them the file checks as damaged.
            let mut out: Vec<Entry> = (6..p.len()).map(|n| marker(&p[..n])).collect();
            out.extend([
                marker(&p),
                kv_entry(&p, 4, vec![1, 0]),
                kv_entry(&p, 5, tokens.to_vec()),
                kv_entry(&p, 6, compiled),
            ]);
            out
        };
        // Calculations and conditions of an object (all of them for a new one).
        let node_entries = |n: &LayoutObject, o: Option<&LayoutObject>| -> Vec<Entry> {
            let mut out = Vec::new();
            for sub in NODE_CALCS {
                let Some(NodeCalc::Calc(new_calc)) = node_calc(n, sub) else {
                    if sub == 138 && o.is_none_or(|o| o.conditions != n.conditions) {
                        out.extend(condition_entries(l, n, &calc_entries));
                    }
                    continue;
                };
                if o.and_then(|o| node_calc(o, sub)) == Some(NodeCalc::Calc(new_calc))
                    || new_calc.is_none()
                {
                    continue;
                }
                if let Some(t) = new_calc {
                    // A web viewer's address is one level down (`.[128].[5]`).
                    let path: &[u32] = if sub == 128 { &[128, 5] } else { &[sub] };
                    out.extend(calc_entries(n.id, path, t));
                }
            }
            if o.is_none_or(|o| o.format != n.format)
                && let Some(f) = &n.format
            {
                out.push(kv_entry(&node(n.id), 13, f.encode()));
            }
            // ponytail: the sort fields do not join the field index `[L].[1]`
            // (`fmstore::layouts::add_object` enters them for a new portal).
            if o.is_none_or(|o| o.portal_sort != n.portal_sort) && !n.portal_sort.is_empty() {
                let b = crate::graph::sort_bytes(&n.portal_sort);
                out.push(kv_entry(&node(n.id), 10, b));
            }
            out
        };
        for n in &new.objects {
            let Some(o) = olds.get(&n.id) else { continue };
            if (o.text != n.text || o.text_runs != n.text_runs)
                && let Some(t) = &n.text
            {
                add.extend(text_entries(&node(n.id), t, &n.text_runs));
                if n.kind == 12 {
                    add.extend(calc_entries(n.id, &[2], &text_literal_tokens(t)));
                }
            }
            if o.name != n.name {
                add.push(kv_entry(&node(n.id), 16, encode_text(&n.name)));
            }
            if let Some(p) = button_params(n).filter(|p| button_params(o).as_ref() != Some(p)) {
                add.extend(p.entries(&[4, 5, l, 5, n.id as u32, 17]));
            }
            add.extend(node_entries(n, Some(o)));
        }
        for n in &added {
            add.push(marker(&node(n.id)));
            if let Some(t) = &n.text {
                add.extend(text_entries(&node(n.id), t, &n.text_runs));
                if n.kind == 12 {
                    add.extend(calc_entries(n.id, &[2], &text_literal_tokens(t)));
                }
            }
            for (k, v) in protos_of
                .get(&n.id)
                .map(|p| p.1.clone())
                .unwrap_or_default()
            {
                // The object's own formats replace the prototype's.
                if k != 13 || n.format.is_none() {
                    add.push(kv_entry(&node(n.id), k, v));
                }
            }
            add.push(kv_entry(&node(n.id), 16, encode_text(&n.name)));
            let seed = (l as u64) << 32 | n.id;
            add.push(kv_entry(&node(n.id), 216, fresh_uuid(seed)));
            add.push(kv_entry(&node(n.id), 217, fresh_uuid(seed)));
            if let Some(p) = button_params(n) {
                add.extend(p.entries(&[4, 5, l, 5, n.id as u32, 17]));
            }
            add.extend(node_entries(n, None));
        }
        // Last object id: `[4].[5].[L].[5]` key 0.
        let max_new = new.objects.iter().map(|o| o.id).max().unwrap_or(0);
        let mut last = 0;
        for e in &entries {
            if let (Some([4, 5, x, 5]), Some((0, d))) = (ipath(e).as_deref(), entry_kv(e))
                && *x == l
            {
                last = read_len_int(&d).unwrap_or(0);
            }
        }
        if max_new > last {
            entries.retain(|e| {
                !(ipath(e).as_deref() == Some(&[4, 5, l, 5])
                    && entry_kv(e).is_some_and(|x| x.0 == 0))
            });
            if !entries
                .iter()
                .any(|e| ipath(e).as_deref() == Some(&[4, 5, l, 5]) && e.item == [0x80])
            {
                add.push(marker(&[4, 5, l, 5]));
            }
            add.push(kv_entry(&[4, 5, l, 5], 0, len_int(max_new)));
        }

        // Spatial index [L].[10]: key (top u16, left u16, id − 1 u16) of the
        // object's absolute position; tab order [L].[21].
        let mut index_add = Vec::new();
        entries.retain(|e| {
            let p = ipath(e);
            let in_tabs = p.as_deref() == Some(&[4, 5, l, 21]);
            let in_index = p.as_deref() == Some(&[4, 5, l, 10]);
            if !in_tabs && !in_index || e.item.first() == Some(&0x80) {
                return true;
            }
            let Ok(chunks) = crate::chunk::parse(&e.item) else {
                return true;
            };
            let (key, data) = match chunks.first() {
                Some(crate::Chunk::KvLong { key, data }) => (Some(key.to_vec()), data.to_vec()),
                Some(crate::Chunk::Kv { data, .. }) => (None, data.to_vec()),
                _ => return true,
            };
            let Some(id) = index_ref(&data).map(|x| x as u64) else {
                return true;
            };
            if deleted.contains(&id) {
                return false;
            }
            if let (Some(k), Some(o), Some(n)) = (key, olds.get(&id), news.get(&id))
                && k.len() == 6
            {
                let (a, b) = (old.absolute(o), new.absolute(n));
                if (a.top, a.left) != (b.top, b.left) {
                    let at = |i: usize| u16::from_be_bytes([k[i], k[i + 1]]) as f64;
                    let mv =
                        |v: f64, d: f64| ((v + d).round().clamp(0.0, 65535.0) as u16).to_be_bytes();
                    let mut nk = mv(at(0), b.top - a.top).to_vec();
                    nk.extend(mv(at(2), b.left - a.left));
                    nk.extend_from_slice(&k[4..]);
                    index_add.push(Entry {
                        path: e.path.clone(),
                        item: write::encode(&Item::KvLong { key: nk, data }),
                    });
                    return false;
                }
            }
            true
        });
        add.extend(index_add);
        for n in added
            .iter()
            .filter(|n| n.parent.is_none() && indexed_kind(n.kind))
        {
            let b = new.absolute(n);
            let u = |v: f64| (v.round().clamp(0.0, 65535.0) as u16).to_be_bytes();
            let mut key = u(b.top).to_vec();
            key.extend(u(b.left));
            key.extend(((n.id.saturating_sub(1)) as u16).to_be_bytes());
            add.push(Entry {
                path: spelled(&[4, 5, l, 10]),
                item: write::encode(&Item::KvLong {
                    key,
                    data: object_ref(n.id),
                }),
            });
        }

        // Tab order: the object's node key 7 = `00 n`.
        // The layout's tab order (as edited), then new fields, web viewers,
        // slide controls and button bars, as FileMaker adds them.
        let mut tabs: Vec<u64> = new
            .tab_order
            .iter()
            .copied()
            .filter(|id| news.contains_key(id))
            .collect();
        for n in &added {
            let web = n
                .external
                .is_some_and(|e| e.0 == crate::layouts::WEB_VIEWER);
            if (matches!(n.kind, 1 | 16 | 18) || web) && !tabs.contains(&n.id) {
                tabs.push(n.id);
            }
        }
        if tabs != old_tabs {
            entries.retain(|e| {
                let p = ipath(e);
                let in_tabs = p.as_deref() == Some(&tab_path) && e.item != [0x80];
                let tab_key = p.as_ref().is_some_and(|p| {
                    p.len() == 5 && p[..4] == [4, 5, l, 5] && old_tabs.contains(&(p[4] as u64))
                }) && entry_kv(e).is_some_and(|x| x.0 == 7);
                !in_tabs && !tab_key
            });
            if !entries
                .iter()
                .any(|e| ipath(e).as_deref() == Some(&tab_path) && e.item == [0x80])
            {
                add.push(marker(&tab_path));
            }
            for (i, id) in tabs.iter().enumerate() {
                add.push(kv_entry(&tab_path, 129 + i as u32, object_ref(*id)));
                add.push(kv_entry(
                    &node(*id),
                    7,
                    (i as u16 + 1).to_be_bytes().to_vec(),
                ));
            }
        }

        // Parts: patched in place, or the whole `[L].[3]` rewritten when
        // parts were added, removed or reordered. Each part lists the
        // top-level objects whose top lies in it (key 7).
        let lists: Vec<Vec<u8>> = new
            .parts
            .iter()
            .map(|p| {
                let mut ids: Vec<u64> = new
                    .objects
                    .iter()
                    .filter(|o| o.parent.is_none())
                    .filter(|o| o.bounds.top >= p.top && o.bounds.top < p.top + p.height)
                    .map(|o| o.id)
                    .collect();
                ids.sort_unstable();
                let mut v = (ids.len() as u32).to_be_bytes().to_vec();
                for id in ids {
                    let r = [vec![1], path_elem(id as u32)].concat();
                    v.push(r.len() as u8);
                    v.extend(r);
                }
                v
            })
            .collect();
        let same_parts = old.parts.len() == new.parts.len()
            && old
                .parts
                .iter()
                .zip(&new.parts)
                .all(|(a, b)| (a.id, a.kind) == (b.id, b.kind));
        let raw_parts: BTreeMap<u32, Vec<u8>> = entries
            .iter()
            .filter_map(|e| match (ipath(e).as_deref(), entry_kv(e)) {
                (Some([4, 5, x, 3, p]), Some((2, d))) if *x == l => Some((*p, d)),
                _ => None,
            })
            .collect();
        let part_msg = |n: &crate::layouts::Part| -> Vec<u8> {
            match (
                raw_parts.get(&n.id),
                old.parts
                    .iter()
                    .find(|o| (o.id, o.kind) == (n.id, n.kind) && n.id != 0),
            ) {
                (Some(raw), Some(o)) => ly::patch_part(raw, o, n),
                _ => ly::new_part(n),
            }
        };
        if same_parts {
            for e in entries.iter_mut() {
                let ip = ipath(e);
                let (Some([4, 5, x, 3, p]), Some((k, d))) = (ip.as_deref(), entry_kv(e)) else {
                    continue;
                };
                let Some(i) = new.parts.iter().position(|n| n.id == *p) else {
                    continue;
                };
                if *x != l {
                    continue;
                }
                let out = match k {
                    2 => part_msg(&new.parts[i]),
                    7 => lists[i].clone(),
                    _ => continue,
                };
                if out != d {
                    e.item = write::encode(&Item::Kv { key: k, data: out });
                }
            }
        } else {
            entries.retain(|e| {
                !matches!(ipath(e).as_deref(), Some([4, 5, x, 3, ..]) if *x == l)
                    || e.path.len() == 4 && e.item == [0x80]
            });
            let pp = [4, 5, l, 3];
            add.push(kv_entry(&pp, 0, len_int(new.parts.len() as u64)));
            for (i, n) in new.parts.iter().enumerate() {
                let p = [4, 5, l, 3, i as u32 + 1];
                add.push(marker(&p));
                add.push(kv_entry(&p, 2, part_msg(n)));
                add.push(kv_entry(&p, 7, lists[i].clone()));
            }
        }

        // Header (key 2 of the layout and of its catalog entry): table
        // occurrence, width, menu set, printing; options (241) and flags
        // (240), kept in both places; name.
        let catalog = [4, 1, 7, l];
        let mut seen = BTreeSet::new();
        for e in entries.iter_mut() {
            let p = ipath(e);
            let Some((key, d)) = entry_kv(e) else {
                continue;
            };
            let header = p.as_deref() == Some(&lp);
            if !header && p.as_deref() != Some(&catalog) {
                continue;
            }
            if let (240 | 241, true) = (key, old.flags != new.flags || old.options != new.options) {
                seen.insert((header, key));
                let v = if key == 240 { new.flags } else { new.options };
                e.item = write::encode(&Item::Kv {
                    key,
                    data: v.to_be_bytes().to_vec(),
                });
                continue;
            }
            let any = old.table_occurrence != new.table_occurrence
                || old.menu_set != new.menu_set
                || header
                    && (old.width != new.width
                        || old.columns != new.columns
                        || old.margins != new.margins);
            if key != 2 || !any {
                continue;
            }
            let Some(mut m) = crate::pb::MsgBuf::parse(&d) else {
                continue;
            };
            use crate::pb::Field::{F64, Varint};
            if old.table_occurrence != new.table_occurrence {
                m.set(2, Varint(new.table_occurrence));
            }
            if old.menu_set != new.menu_set {
                m.set(3, Varint(new.menu_set));
            }
            if header && old.width != new.width {
                m.set(8, F64(new.width));
            }
            if header && old.columns != new.columns {
                m.set(11, Varint(new.columns));
            }
            if header && old.margins != new.margins {
                let mut g = m.msg(12);
                for (f, v) in (1..).zip(new.margins) {
                    g.set(f, F64(v));
                }
                m.set_msg(12, &g);
            }
            e.item = write::encode(&Item::Kv {
                key: 2,
                data: m.encode(),
            });
        }
        // FileMaker writes key 240 of a layout only once it is not 0.
        for (header, key, v) in [
            (true, 241, new.options),
            (true, 240, new.flags),
            (false, 241, new.options),
            (false, 240, new.flags),
        ] {
            if (old.flags != new.flags || old.options != new.options)
                && v != 0
                && !seen.contains(&(header, key))
            {
                let p = if header {
                    lp.to_vec()
                } else {
                    catalog.to_vec()
                };
                add.push(kv_entry(&p, key, v.to_be_bytes().to_vec()));
            }
        }
        if old.triggers != new.triggers {
            write_triggers(&mut entries, &mut add, &lp, &new.triggers, Some(l));
        }
        for n in &new.objects {
            let before = olds.get(&n.id).map_or(&[][..], |o| o.triggers.as_slice());
            if before != n.triggers.as_slice() {
                write_triggers(&mut entries, &mut add, &node(n.id), &n.triggers, None);
            }
        }
        if old.name != new.name {
            renamed.push((l, new.name.clone()));
        }
        for n in new.objects.iter().filter(|n| n.chart.is_some()) {
            let o = olds.get(&n.id).copied();
            if o.is_none_or(|o| o.chart != n.chart) {
                charts.push((l, n, o));
            }
        }
        if old.theme != new.theme {
            themes.push((l, new.theme));
        }
        // A new button may carry its prototype's icon: every one is set.
        for n in new.objects.iter().filter(|n| n.kind == ly::kind::BUTTON) {
            if olds.get(&n.id).is_none_or(|o| o.icon != n.icon) {
                buttons.push((l, n));
            }
        }
        entries.extend(add);
    }
    write::sort(&mut entries);
    // Node markers written twice (a sub-node's levels) once.
    entries.dedup_by(|a, b| a.item == [0x80] && a.path == b.path && a.item == b.item);
    let mut out = write::build(&file.bytes()[..crate::SECTOR], &entries)?;
    if !renamed.is_empty() {
        // Names: both name keys and the collation-keyed name index.
        let mut ed = crate::schema_edit::Editor::open(&File::from_bytes(out)?)?;
        for (l, name) in renamed {
            // An empty name is refused by the editor and kept as it was.
            let _ = ed.rename_layout(l, &name);
        }
        out = ed.finish()?;
    }
    for (l, n, o) in charts {
        write_chart(&mut out, l, n, o)?;
    }
    for (l, n) in buttons {
        write_button_icon(&mut out, l, n)?;
    }
    for (l, t) in themes {
        let storage = fmstore::update::Layout::default();
        fmstore::layouts::set_layout_theme(&mut out, l, t, AUTHOR, storage)
            .map_err(|e| Error::Layout(e.to_string()))?;
    }
    Ok(out)
}

/// LAY-10 §2.3: button (or segment) `n`'s 16.4–16.6 through
/// `fmstore::layouts::set_button_icon`; without an icon the size stays and
/// the display is « label only ». Its icon must be in the library
/// (`crate::containers::save_icons`).
fn write_button_icon(
    out: &mut Vec<u8>,
    l: u32,
    n: &crate::layouts::LayoutObject,
) -> Result<(), Error> {
    use fmstore::layouts::{BUTTON_LABEL_ONLY, ButtonIcon};
    let err = |e: &dyn std::fmt::Display| Error::Layout(e.to_string());
    let objs = fmstore::layouts::read_objects(out, l).map_err(|e| err(&e))?;
    let Some(cur) = objs
        .objects
        .iter()
        .find(|o| u64::from(o.id) == n.id)
        .and_then(|o| o.button_icon())
    else {
        return Ok(());
    };
    let want = match n.icon {
        Some(i) => ButtonIcon {
            icon: Some(i.picture),
            size: u64::from(i.size),
            display: u64::from(i.position),
        },
        None => ButtonIcon {
            icon: None,
            display: BUTTON_LABEL_ONLY,
            ..cur
        },
    };
    if want == cur {
        return Ok(());
    }
    let storage = fmstore::update::Layout::default();
    fmstore::layouts::set_button_icon(out, l, n.id as u32, want, AUTHOR, storage)
        .map_err(|e| err(&e))
}

/// Who `fmstore` records as the last to change a layout.
pub const AUTHOR: fmstore::tables::Author<'static> = fmstore::tables::Author {
    user: "BaseCraft",
    account: "BaseCraft",
};

/// Writes chart `n` (old version `o`) through `fmstore::charts`: every
/// calculation sub-node either holds (`Some`) or loses (`None`), then the
/// settings block.
fn write_chart(
    out: &mut Vec<u8>,
    l: u32,
    n: &crate::layouts::LayoutObject,
    o: Option<&crate::layouts::LayoutObject>,
) -> Result<(), Error> {
    let Some(c) = n.chart.as_deref() else {
        return Ok(());
    };
    let mut subs: BTreeSet<u16> = c.calcs.iter().map(|x| x.0).collect();
    if let Some(old) = o.and_then(|o| o.chart.as_deref()) {
        subs.extend(old.calcs.iter().map(|x| x.0));
    }
    let calcs: Vec<_> = subs.into_iter().map(|k| (k, c.calc(k).cloned())).collect();
    fmstore::charts::update_chart(
        out,
        l,
        n.id as u32,
        &calcs,
        c.settings.as_ref(),
        AUTHOR,
        fmstore::update::Layout::default(),
    )
    .map_err(|e| Error::Layout(e.to_string()))
}

/// Rewrites the script triggers of a layout (`owner` = `[4].[5].[L]`) or
/// a layout object (`[4].[5].[L].[5].[obj]`): node `.[48]` key 4 = u16
/// count, `.[48].[5].[128 + event]` (spelled `00 e`) key 1 = the record,
/// `.[49]` = its parameter (keys 4, 5, 6 as for other calculations). The
/// node goes when there are no triggers left. For a layout, `catalog`
/// also sets the count FileMaker keeps in its catalog entry
/// (`[4].[1].[7].[L]` key 48, u32; object triggers are not counted there).
fn write_triggers(
    entries: &mut Vec<Entry>,
    add: &mut Vec<Entry>,
    owner: &[u32],
    ts: &[crate::triggers::Trigger],
    catalog: Option<u32>,
) {
    let n = owner.len();
    entries.retain(|e| !ipath(e).is_some_and(|p| p.len() > n && p[..n] == *owner && p[n] == 48));
    if let Some(l) = catalog {
        let count = (ts.len() as u32).to_be_bytes().to_vec();
        let mut listed = false;
        for e in entries.iter_mut() {
            if ipath(e).as_deref() == Some(&[4, 1, 7, l]) && entry_kv(e).is_some_and(|x| x.0 == 48)
            {
                listed = true;
                e.item = write::encode(&Item::Kv {
                    key: 48,
                    data: count.clone(),
                });
            }
        }
        if !listed && !ts.is_empty() {
            add.push(kv_entry(&[4, 1, 7, l], 48, count));
        }
    }
    if ts.is_empty() {
        return;
    }
    let node: Vec<u32> = owner.iter().copied().chain([48]).collect();
    add.push(marker(&node));
    add.push(kv_entry(&node, 4, (ts.len() as u16).to_be_bytes().to_vec()));
    let list: Vec<u32> = node.iter().copied().chain([5]).collect();
    add.push(marker(&list));
    for t in ts {
        // `00 e`, as FileMaker spells it (`[48].[5].[229]` = `00 65`).
        let mut path = spelled(&list);
        path.push(vec![(t.event >> 8) as u8 & 0x7F, t.event as u8]);
        add.push(Entry {
            path: path.clone(),
            item: vec![0x80],
        });
        add.push(kv(path.clone(), 1, crate::triggers::encode_record(t)));
        if let Some(p) = &t.parameter {
            path.push(vec![49]);
            let compiled = crate::calc::compiled(&p.0).unwrap_or_else(|_| p.0.clone());
            add.push(Entry {
                path: path.clone(),
                item: vec![0x80],
            });
            add.push(kv(path.clone(), 4, vec![1, 0]));
            add.push(kv(path.clone(), 5, p.0.clone()));
            add.push(kv(path, 6, compiled));
        }
    }
}

/// Reference to a layout object in its layout's indexes: `00 len 01 id`,
/// then `00 00 00 00 01` (spatial index `[L].[10]`, tab order `[L].[21]`).
fn object_ref(id: u64) -> Vec<u8> {
    let r = [vec![1], path_elem(id as u32)].concat();
    let mut data = vec![0, r.len() as u8];
    data.extend(r);
    data.extend([0, 0, 0, 0, 1]);
    data
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A record edited, one long value changed, one record deleted and
    /// one added: the in-place save reads back as the whole-file rewrite
    /// (records, counts, indexes, every item), follows the page-layout
    /// rules, and leaves most pages as they were.
    #[test]
    fn in_place_save_reads_back_as_the_rewrite() {
        use crate::schema::{DataType, Indexing};
        use crate::schema_edit::{Editor, FieldSpec};
        let blank = crate::schema_edit::new_file("T").unwrap();
        let mut ed = Editor::open(&File::from_bytes(blank).unwrap()).unwrap();
        let t = ed.table_id("T").unwrap();
        let mut field = |name: &str, ty, indexed: bool| {
            let mut f = FieldSpec::new(name, ty);
            if indexed {
                f.storage.indexing = Indexing::All;
            }
            ed.add_field(t, &f).unwrap()
        };
        let (name, n, note) = (
            field("Name", DataType::Text, true),
            field("N", DataType::Number, true),
            field("Note", DataType::Text, false),
        );
        let f = File::from_bytes(ed.finish().unwrap()).unwrap();
        let rec = |i: u32| {
            let mut v = Values::from([
                (name, format!("name {}", i % 37)),
                (n, (i % 11).to_string()),
            ]);
            match i % 500 {
                0 => v.insert(note, format!("long — {}", "x".repeat(1500))),
                _ => v.insert(
                    note,
                    format!("note {i} of a table large enough for many pages"),
                ),
            };
            v
        };
        let first: Records = (1..=3000).map(|i| (i, rec(i))).collect();
        let none = BTreeMap::new();
        let base = save_records_in(&f, &[(t, first.clone())].into(), &none, false).unwrap();
        let base = File::from_bytes(base).unwrap();
        let mut second = first;
        second.insert(
            5,
            Values::from([(name, "Changed".into()), (n, "12".into())]),
        );
        second.remove(&7);
        second.insert(3001, rec(3001));
        second
            .get_mut(&1000)
            .unwrap()
            .insert(note, "short now".into());
        let data = [(t, second)].into();
        let inc = File::from_bytes(save_records_in(&base, &data, &none, true).unwrap()).unwrap();
        let full = File::from_bytes(save_records_in(&base, &data, &none, false).unwrap()).unwrap();

        let table = &schema::tables(&inc).unwrap()[0];
        assert_eq!(
            schema::records(&inc, table).unwrap(),
            schema::records(&full, table).unwrap()
        );
        assert_eq!(
            schema::modification_counts(&inc, t).unwrap(),
            schema::modification_counts(&full, t).unwrap()
        );
        assert_eq!(last_record_id(&inc, t).unwrap(), 3001);
        for f in [name, n] {
            let idx = |x: &File| fmstore::index::read_index(x.bytes(), t, f as u16).unwrap();
            assert!(!idx(&inc).is_empty());
            assert_eq!(idx(&inc), idx(&full), "index of field {f}");
        }
        let items = |x: &File| fmstore::tree::scan_items(x.bytes()).unwrap();
        assert_eq!(items(&inc), items(&full));
        assert_eq!(fmstore::update::check_layout(inc.bytes()).unwrap(), []);
        assert_eq!(inc.unreached_leaves(), 0);
        // Most pages are kept byte for byte.
        let pages = base.bytes().len() / crate::SECTOR;
        let same = (1..pages)
            .filter(|&p| {
                let r = p * crate::SECTOR..(p + 1) * crate::SECTOR;
                inc.bytes().get(r.clone()) == Some(&base.bytes()[r])
            })
            .count();
        assert!(same * 10 >= pages * 8, "{same} of {pages} pages kept");
    }

    #[test]
    fn len_ints() {
        assert_eq!(len_int(40), [1, 0x28]);
        assert_eq!(len_int(300), [2, 1, 0x2C]);
        assert_eq!(len_int(0), [1, 0]);
        assert_eq!(read_len_int(&[2, 1, 0x2C]), Some(300));
    }

    #[test]
    fn id_sets_match_filemaker() {
        use fmstore::postings::grid_set;
        let p13 = [vec![0x81, 0x01], vec![13]];
        let items = |ids: BTreeSet<u32>| -> Vec<Vec<u8>> {
            id_set_entries(&p13, &grid_set(&ids))
                .unwrap()
                .into_iter()
                .map(|e| e.item)
                .collect()
        };
        assert_eq!(items(BTreeSet::from([1])), [vec![0x00, 0x01]]);
        assert_eq!(
            items(BTreeSet::from([1, 2])),
            [vec![0x03, 0x00, 0, 0, 0, 6]]
        );
        assert_eq!(
            items((1..=40).collect()),
            [vec![0x05, 0x00, 0xFF, 0xFF, 0xFF, 0xFE, 0, 0, 1, 0xFF]]
        );
        // 32 767 records: 9 pieces on the 3 968 grid (REC-01 v1.2 V15).
        assert_eq!(items((1..=32_767).collect()).len(), 9);
        assert_eq!(counter_value(128), [0x02, 0x80, 0x00]);
        assert_eq!(read_counter(&[0x03, 0xC1, 0x46, 0x20]), Some(100_000));
        assert_eq!(read_counter(&[0x02, 0x01, 0x2C]), Some(300));
    }

    #[test]
    fn values_inline_or_in_subpath() {
        let rec = vec![vec![0x80, 2], vec![5], vec![1]];
        // Seen in FileMaker: "P-001" inline as `06 06 05 …`.
        let e = value_entries(&rec, 6, "P-001");
        assert_eq!(e.len(), 1);
        assert_eq!(e[0].item, [0x06, 0x06, 0x05, 0x0A, 0x77, 0x6A, 0x6A, 0x6B]);
        // Repetitions, as FileMaker wrote them: field 7 rep 2 = "b",
        // field 131 rep 3 = "u3"; long values under the same spelling.
        let e = value_entries(&rec, schema::rep_key(7, 2), "b");
        assert_eq!(e[0].item, [0x09, 0x07, 0x02, 0x38]);
        let e = value_entries(&rec, schema::rep_key(131, 3), "u3");
        assert_eq!(e[0].item, [0x12, 0x80, 0x03, 0x03, 0x2F, 0x69]);
        let e = value_entries(&rec, schema::rep_key(12, 2), "04\u{E000}");
        assert_eq!(e[0].path.last(), Some(&vec![0x0C, 0x02]));
        // An em dash takes 2 bytes: sub-path with byte and character counts.
        let e = value_entries(&rec, 3, "Café crème — spécial");
        assert_eq!(e[1].item, [0x05, 0, 0, 0, 0, 0x15, 0, 0, 0, 0x14]);
        assert_eq!(e[2].item[..3], [0x06, 0x01, 0x15]);
        // Over 1000 bytes: chunks of 1000, and a third u32 in key 0.
        let e = value_entries(&rec, 6, &"p".repeat(1001));
        assert_eq!(
            e[1].item,
            [6, 0, 12, 0, 0, 3, 0xE9, 0, 0, 3, 0xE9, 0, 0, 0, 4]
        );
        assert_eq!(e.len(), 4);
    }
}
