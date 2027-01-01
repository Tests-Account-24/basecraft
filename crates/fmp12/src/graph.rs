//! Relationship graph: table occurrences (`[3].[17]`) and relationships (`[3].[251]`).

use std::collections::BTreeMap;

use fmstore::relations::SortEntry;
use fmstore::tree::{Item, scan_under_each};

use crate::save::path_elem;
use crate::scripts::{FieldRef, SortOrder};
use crate::{Error, File, path_int, store_id};

#[derive(Debug, Clone, Default, PartialEq)]
pub struct TableOccurrence {
    /// Internal id (≥ 128). FileMaker's XML shows `0x104000 | id`.
    pub id: u32,
    pub name: String,
    /// Base table id; for a table of another file, [`external_id`].
    pub base_table: u32,
    pub top: f32,
    pub left: f32,
    pub width: f32,
    pub height: f32,
    /// 🔸 SCH-04 §2.7: the first u32 after the box, not identified (the
    /// XML's `height`); kept as stored.
    pub collapsed_height: u32,
    /// SCH-04 §2.7 display state: 0 all fields, 1 key fields only, 2 the
    /// name only.
    pub state: u32,
    /// Position in the order index `03/11/01/03` (§2.7: the drawing order,
    /// 1 = drawn on top); 0 when not listed. Read by [`table_occurrences`].
    pub order: u32,
    pub rgba: [u8; 4],
    pub raw: Vec<u8>,
}

/// The id in memory of table `table` of data source `source`'s file: ids
/// of the two files must not be taken for each other. Never written.
pub fn external_id(source: u32, table: u32) -> u32 {
    1 << 31 | (source & 0x7FFF) << 16 | table & 0xFFFF
}

/// The data source of a table id made by [`external_id`].
pub fn external_source(table: u32) -> Option<u32> {
    (table >> 31 == 1).then_some(table >> 16 & 0x7FFF)
}

/// The table's id in its own file.
pub fn native_id(table: u32) -> u32 {
    match external_source(table) {
        Some(_) => table & 0xFFFF,
        None => table,
    }
}

impl TableOccurrence {
    fn mark_external(&mut self) {
        let s = self.source();
        if s != 0 {
            self.base_table = external_id(s, self.base_table);
        }
    }

    /// SCH-04 §2.5: the external data source of the occurrence (entry of
    /// the catalog `20`), 0 for a table of this file.
    pub fn source(&self) -> u32 {
        if self.raw.get(1..3).is_none_or(|b| b == [1, 0]) {
            return 0;
        }
        fmstore::occurrences::OccDef::parse(&self.raw).map_or(0, |d| d.source)
    }
}

/// Join operator of a relationship predicate (FORMAT.md §7).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JoinOp {
    Equal,
    NotEqual,
    Less,
    LessOrEqual,
    Greater,
    GreaterOrEqual,
    /// Cartesian product (×): every record matches.
    Cartesian,
    Unknown(u8),
}

impl JoinOp {
    pub fn from_code(c: u8) -> JoinOp {
        use JoinOp::*;
        match c {
            0 => Equal,
            1 => NotEqual,
            2 => Less,
            3 => LessOrEqual,
            4 => Greater,
            5 => GreaterOrEqual,
            6 => Cartesian,
            n => Unknown(n),
        }
    }

    pub fn code(self) -> u8 {
        use JoinOp::*;
        match self {
            Equal => 0,
            NotEqual => 1,
            Less => 2,
            LessOrEqual => 3,
            Greater => 4,
            GreaterOrEqual => 5,
            Cartesian => 6,
            Unknown(n) => n,
        }
    }

    /// The symbol FileMaker shows: `=`, `≠`, `<`, `≤`, `>`, `≥`, `×`.
    pub fn symbol(self) -> &'static str {
        use JoinOp::*;
        match self {
            Equal => "=",
            NotEqual => "≠",
            Less => "<",
            LessOrEqual => "≤",
            Greater => ">",
            GreaterOrEqual => "≥",
            Cartesian => "×",
            Unknown(_) => "?",
        }
    }

    /// Reads a symbol (also the ASCII spellings `!=`, `<>`, `<=`, `>=`, `x`, `*`).
    pub fn parse(s: &str) -> Option<JoinOp> {
        use JoinOp::*;
        Some(match s.trim() {
            "=" | "==" => Equal,
            "≠" | "!=" | "<>" => NotEqual,
            "<" => Less,
            "≤" | "<=" => LessOrEqual,
            ">" => Greater,
            "≥" | ">=" => GreaterOrEqual,
            "×" | "x" | "X" | "*" => Cartesian,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Predicate {
    pub op: JoinOp,
    pub left_field: u32,
    pub right_field: u32,
}

/// One key of a stored sort order (FND-04 §2.9): a relationship's side, a
/// portal's, or a Sort Records step's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SortKey {
    /// Table occurrence of the field (the sorted side).
    pub to: u32,
    pub field: u32,
    pub repetition: u16,
    pub order: SortOrder,
    /// « Retrier selon rubrique de type Statistique »: the occurrence and
    /// id of the summary field.
    pub summary: Option<(u32, u32)>,
    /// « Ignorer la langue de la rubrique »: the language's W3 code, 0 for
    /// the field's own.
    pub language: u32,
}

impl SortKey {
    /// A key without a summary field or a language.
    pub fn new(to: u32, field: u32, order: SortOrder) -> Self {
        SortKey {
            to,
            field,
            repetition: 1,
            order,
            summary: None,
            language: 0,
        }
    }

    pub fn at(&self) -> FieldRef {
        FieldRef {
            to: self.to,
            field: self.field,
            repetition: self.repetition,
        }
    }

    /// The stored entry as a key.
    pub(crate) fn read(e: &SortEntry) -> Self {
        use fmstore::runtime::foundsteps::{SortDir, sort_order};
        SortKey {
            to: store_id(e.occ),
            field: store_id(e.field),
            repetition: u16::from_be_bytes(e.rep),
            order: match sort_order(e) {
                SortDir::ValueList(v) => SortOrder::Custom(store_id(v)),
                SortDir::ReversedValueList(v) => SortOrder::CustomReversed(store_id(v)),
                SortDir::Descending => SortOrder::Descending,
                SortDir::Ascending => SortOrder::Ascending,
            },
            summary: e.summary.map(|(o, f)| (store_id(o), store_id(f))),
            language: e.language,
        }
    }

    /// The stored entry. A value-list order is written with direction `02`,
    /// reversed with `01` (FND-04 v1.2 §2.9.1).
    fn entry(&self) -> SortEntry {
        use crate::valuelists::occ;
        let descending = self.order == SortOrder::Descending;
        let mut e = SortEntry::new(occ(self.to), self.field, descending);
        e.rep = self.repetition.to_be_bytes();
        match self.order {
            SortOrder::Custom(v) => {
                e.value_list = Some(v);
                e.direction = fmstore::relations::VALUE_LIST;
            }
            SortOrder::CustomReversed(v) => {
                e.value_list = Some(v);
                e.direction = fmstore::relations::DESCENDING;
            }
            _ => {}
        }
        e.summary = self.summary.map(|(o, f)| (occ(o), f));
        e.language = self.language;
        e
    }
}

impl From<(FieldRef, SortOrder)> for SortKey {
    fn from((f, order): (FieldRef, SortOrder)) -> Self {
        SortKey {
            repetition: f.repetition,
            ..SortKey::new(f.to, f.field, order)
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Relationship {
    pub id: u32,
    pub left: u32,
    pub right: u32,
    pub predicates: Vec<Predicate>,
    /// Sort order of the left side's records (empty: unsorted).
    pub left_sort: Vec<SortKey>,
    /// Sort order of the right side's records.
    pub right_sort: Vec<SortKey>,
    pub raw: Vec<u8>,
}

/// Option flags, the last byte of key 2 (FORMAT.md §7).
pub const RIGHT_DELETE: u8 = 0x01;
pub const LEFT_DELETE: u8 = 0x02;
pub const RIGHT_CREATE: u8 = 0x10;
pub const LEFT_CREATE: u8 = 0x20;
pub const RIGHT_SORT: u8 = 0x40;
pub const LEFT_SORT: u8 = 0x80;

impl Relationship {
    pub fn flags(&self) -> u8 {
        self.raw.last().copied().unwrap_or(0)
    }
    pub fn left_cascade_create(&self) -> bool {
        self.flags() & LEFT_CREATE != 0
    }
    pub fn right_cascade_create(&self) -> bool {
        self.flags() & RIGHT_CREATE != 0
    }
    /// Left records are deleted when a related right record is deleted.
    pub fn left_cascade_delete(&self) -> bool {
        self.flags() & LEFT_DELETE != 0
    }
    pub fn right_cascade_delete(&self) -> bool {
        self.flags() & RIGHT_DELETE != 0
    }
}

/// Decodes a table-occurrence reference `03 D0 hi lo` (id = 128 + hi:lo).
pub fn to_ref(b: &[u8]) -> Option<u32> {
    match b {
        [3, 0xD0, hi, lo] => Some(128 + u16::from_be_bytes([*hi, *lo]) as u32),
        _ => None,
    }
}

fn f32_at(b: &[u8], i: usize) -> f32 {
    b.get(i..i + 4)
        .map_or(0.0, |x| f32::from_be_bytes([x[0], x[1], x[2], x[3]]))
}

/// Field reference inside a join predicate: `len, len of the path-int, path-int field id`.
fn field_ref(b: &[u8]) -> Option<(u32, &[u8])> {
    let n = *b.first()? as usize;
    let r = b.get(1..1 + n)?;
    Some((path_int(r.get(1..)?)?, &b[1 + n..]))
}

/// A join predicate (`[3].[251].[5].[R].[3]` keys 1…n): `op | len 01 field | len 01 field`.
pub fn parse_predicate(b: &[u8]) -> Option<Predicate> {
    let op = JoinOp::from_code(*b.first()?);
    let (left_field, rest) = field_ref(&b[1..])?;
    let (right_field, _) = field_ref(rest)?;
    Some(Predicate {
        op,
        left_field,
        right_field,
    })
}

/// Field reference: `02 01 07`, from 128 on `03 02 80 00`, the key's own
/// length before it (SCR-01 §2.3.1, SCH-04 §2.1, and in formulas). 🔸 Not
/// seen from 128 on in a relationship, a lookup, a summary or a validation.
pub(crate) fn fref(f: u32) -> Vec<u8> {
    let e = path_elem(f);
    let mut v = vec![1 + e.len() as u8, e.len() as u8];
    v.extend(e);
    v
}

/// Table occurrence reference `len 03 D0 hi lo`.
pub(crate) fn len_to(to: u32) -> Vec<u8> {
    let [hi, lo] = (to.saturating_sub(128) as u16).to_be_bytes();
    vec![4, 3, 0xD0, hi, lo]
}

pub fn predicate_bytes(p: &Predicate) -> Vec<u8> {
    [vec![p.op.code()], fref(p.left_field), fref(p.right_field)].concat()
}

/// A sort order: u32 count, then the stored entries, encoded by `fmstore`
/// (SCH-04 §2.3, SCR-15 §2.2).
pub(crate) fn sort_bytes(keys: &[SortKey]) -> Vec<u8> {
    let mut list = Vec::new();
    let mut n = 0u32;
    for k in keys {
        // An identifier too large for a key number is left out.
        let mut b = Vec::new();
        if k.entry().encode(&mut b).is_some() {
            list.extend(b);
            n += 1;
        }
    }
    [n.to_be_bytes().to_vec(), list].concat()
}

/// Reads a sort order at the start of `b`; returns it and the rest.
pub(crate) fn parse_sort(b: &[u8]) -> Option<(Vec<SortKey>, &[u8])> {
    // Options first, then the count (FND-D2 R1).
    let n = u16::from_be_bytes(b.get(2..4)?.try_into().ok()?);
    let mut rest = &b[4..];
    let mut keys = Vec::new();
    for _ in 0..n {
        let (e, r) = SortEntry::take(rest)?;
        rest = r;
        keys.push(SortKey::read(&e));
    }
    Some((keys, rest))
}

/// Key 2 of a relationship: `04 TOref (left) 04 TOref (right) | right
/// side's sort order | left side's sort order | 00 00 00 | flags`.
pub fn relationship_bytes(
    left: u32,
    right: u32,
    left_sort: &[SortKey],
    right_sort: &[SortKey],
    flags: u8,
) -> Vec<u8> {
    let mut b = len_to(left);
    b.extend(len_to(right));
    b.extend(sort_bytes(right_sort));
    b.extend(sort_bytes(left_sort));
    b.extend([0, 0, 0, flags]);
    b
}

/// Fills a relationship from its key 2.
pub fn read_relationship(r: &mut Relationship, data: &[u8]) {
    r.raw = data.to_vec();
    r.left = data.get(1..5).and_then(to_ref).unwrap_or(0);
    r.right = data.get(6..10).and_then(to_ref).unwrap_or(0);
    if let Some((right, rest)) = data.get(10..).and_then(parse_sort)
        && let Some((left, _)) = parse_sort(rest)
    {
        r.right_sort = right;
        r.left_sort = left;
    }
}

/// The table occurrences, by id, read by `fmstore` (SCH-04 §2.2).
pub fn table_occurrences(file: &File) -> Result<Vec<TableOccurrence>, Error> {
    // The catalog is under `[3]`: the rest of a large file is not read.
    let sub = file.subset(|a, _| a == 3)?;
    let order: std::collections::BTreeMap<u32, u32> =
        fmstore::tables::read_catalog(sub.bytes(), &fmstore::tables::OCCURRENCES)?
            .order
            .into_iter()
            .map(|(pos, id)| (id, pos))
            .collect();
    Ok(fmstore::occurrences::read_occurrences(sub.bytes())?
        .into_values()
        .map(|o| {
            let mut to = TableOccurrence {
                id: store_id(o.id),
                name: o.name,
                order: order.get(&o.id).copied().unwrap_or(0),
                ..Default::default()
            };
            if let Some(d) = o.def {
                to.base_table = store_id(d.table);
                [to.left, to.top, to.width, to.height] = d.frame;
                let [a, b, c, e, f, g, h, i] = d.unknown;
                to.collapsed_height = u32::from_be_bytes([a, b, c, e]);
                to.state = u32::from_be_bytes([f, g, h, i]);
                to.rgba = d.color;
                to.raw = d.encode().unwrap_or_default();
                to.mark_external();
            }
            to
        })
        .collect())
}

/// What a table occurrence last showed in FileMaker (`[TO].[7].[1]`,
/// FORMAT.md §13). BaseCraft never writes it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RecordList {
    /// The occurrence's base table.
    pub table: u32,
    /// Ids of the found records; none when every record showed.
    pub found: fmstore::postings::RecordSet,
    /// The table changed since: its change counter is ahead of the list's
    /// ([`next_counter`]).
    pub old: bool,
    /// Id of the current record.
    pub current: Option<u32>,
    /// Also when a value of the sort changed since ("Semi-sorted").
    pub sorted: bool,
    /// The last sort order: it stays once the records are unsorted.
    pub sort: Vec<SortKey>,
    /// The Sort Records dialog's « Keep records in sorted order ».
    pub keep: bool,
    /// Its « … sort blank records last ».
    pub blank_last: bool,
}

/// The node of occurrence `to`'s record list: its `D0 hi lo`, as in a
/// reference to it, 7, 1.
fn list_node(to: u32) -> [Vec<u8>; 3] {
    [&len_to(to)[2..], &[7], &[1]].map(<[u8]>::to_vec)
}

/// Where the change counter `table` had stands in occurrence `to`'s list.
fn list_counter(to: u32, table: u32) -> Vec<Vec<u8>> {
    [&list_node(to)[..], &[vec![254], path_elem(table)]].concat()
}

/// The value of the one item read, and as a change counter.
fn value(items: &[Item]) -> Option<&Vec<u8>> {
    items.first().map(|(_, v)| v)
}

fn counter(items: &[Item]) -> Option<u32> {
    Some(u32::from_be_bytes(value(items)?[..].try_into().ok()?))
}

/// The change counter of `table` once its records change, `now` until then:
/// ahead of its record lists', which are old from now on. (FileMaker Pro 26
/// leaves them equal to the table's, Pro 17 left one a step ahead.)
pub(crate) fn next_counter(file: &[u8], table: u32, now: u32) -> u32 {
    let all = fmstore::occurrences::read_occurrences(file).unwrap_or_default();
    let of = all.values().filter(|o| {
        let d = o.def.as_ref().filter(|d| d.source == 0);
        d.is_some_and(|d| store_id(d.table) == table)
    });
    let of: Vec<_> = of.map(|o| list_counter(store_id(o.id), table)).collect();
    let lists = scan_under_each(file, &of).unwrap_or_default();
    let last = lists.iter().filter_map(|l| counter(l)).fold(now, u32::max);
    last.wrapping_add(1)
}

/// The record lists of the occurrences `of`, each given with its table; none
/// for one that is damaged or not as described. In one pass: a large file
/// has hundreds of occurrences.
pub fn record_lists(file: &File, of: &[(u32, u32)]) -> BTreeMap<u32, RecordList> {
    // All but `.[8]`, the records in their order: long, and not needed.
    let parts = |&(to, table): &(u32, u32)| {
        let key = |k: u8| [&list_node(to)[..], &[vec![k]]].concat();
        let now = vec![vec![3], vec![16], vec![5], path_elem(table), vec![251]];
        let then = list_counter(to, table);
        [key(2), key(3), key(5), key(10), then, now]
    };
    let paths: Vec<_> = of.iter().flat_map(parts).collect();
    let items = scan_under_each(file.bytes(), &paths).unwrap_or_default();
    let lists = of.iter().zip(items.chunks(6));
    lists
        .filter_map(|((to, table), l)| Some((*to, record_list(*table, l)?)))
        .collect()
}

/// One of them, from its parts.
fn record_list(table: u32, parts: &[Vec<Item>]) -> Option<RecordList> {
    let [sorted, current, found, sort, then, now] = parts else {
        return None;
    };
    // The dialog's two check boxes stand above the order's count.
    let mut sort = value(sort).cloned().unwrap_or_else(|| vec![0; 4]);
    let boxes = std::mem::take(sort.get_mut(1)?);
    Some(RecordList {
        table,
        found: crate::save::record_set(found, 4)?,
        old: counter(now) > counter(then),
        current: value(current).and_then(|v| fmstore::tables::parse_id_value(v)),
        sorted: value(sorted).is_some_and(|v| matches!(v.last(), Some(1 | 2))),
        sort: parse_sort(&sort)?.0,
        keep: boxes & 1 == 0,
        blank_last: boxes & 2 != 0,
    })
}

/// Fills an occurrence from its key 2: `02 01 00 | len, 02, path-int base
/// table | f32 left, top, width, height | u32 🔸 | u32 state | rgba`.
pub fn read_occurrence(to: &mut TableOccurrence, d: &[u8]) {
    let n = d.get(3).copied().unwrap_or(0) as usize;
    to.base_table = d.get(5..4 + n).and_then(path_int).unwrap_or(0);
    let f = 4 + n;
    to.left = f32_at(d, f);
    to.top = f32_at(d, f + 4);
    to.width = f32_at(d, f + 8);
    to.height = f32_at(d, f + 12);
    let u32_at = |i: usize| {
        d.get(i..i + 4)
            .map_or(0, |x| u32::from_be_bytes([x[0], x[1], x[2], x[3]]))
    };
    to.collapsed_height = u32_at(f + 16);
    to.state = u32_at(f + 20);
    if let Some(x) = d.len().checked_sub(4).and_then(|i| d.get(i..)) {
        to.rgba = [x[0], x[1], x[2], x[3]];
    }
    to.raw = d.to_vec();
    to.mark_external();
}

/// Key 2 `d` with the box `frame` (left, top, width, height) and display
/// `state` written over (SCH-04 §2.7); the rest, the 🔸 u32 included, kept.
/// `None` when `d` is too short.
pub fn with_box(d: &[u8], frame: [f32; 4], state: u32) -> Option<Vec<u8>> {
    let f = 4 + *d.get(3)? as usize;
    let mut out = d.to_vec();
    for (i, v) in frame.iter().enumerate() {
        out.get_mut(f + 4 * i..f + 4 * i + 4)?
            .copy_from_slice(&v.to_be_bytes());
    }
    out.get_mut(f + 20..f + 24)?
        .copy_from_slice(&state.to_be_bytes());
    Some(out)
}

/// Definition `d` with the box colour of definition `from`.
pub(crate) fn with_color_of(d: &[u8], from: &[u8]) -> Option<Vec<u8>> {
    let at = |d: &[u8]| Some(4 + *d.get(3)? as usize + 24);
    let (to, src) = (at(d)?, at(from)?);
    let mut out = d.to_vec();
    out.get_mut(to..to + 4)?
        .copy_from_slice(from.get(src..src + 4)?);
    Some(out)
}

/// The relationships, by id, read by `fmstore` (SCH-04 §2.3).
pub fn relationships(file: &File) -> Result<Vec<Relationship>, Error> {
    use fmstore::relations::read_relationships;
    let sort = |s: &[SortEntry]| -> Vec<SortKey> { s.iter().map(SortKey::read).collect() };
    Ok(read_relationships(file.subset(|a, _| a == 3)?.bytes())?
        .rels
        .into_values()
        .map(|r| Relationship {
            id: store_id(r.id),
            left: store_id(r.def.occ1),
            right: store_id(r.def.occ2),
            predicates: r
                .def
                .criteria
                .iter()
                .map(|c| Predicate {
                    op: JoinOp::from_code(c.op.code()),
                    left_field: store_id(c.field1),
                    right_field: store_id(c.field2),
                })
                .collect(),
            left_sort: sort(&r.def.sort1),
            right_sort: sort(&r.def.sort2),
            raw: r.def.encode().unwrap_or_default(),
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(s: &str) -> Vec<u8> {
        (0..s.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
            .collect()
    }

    /// The key's own length stands before it; the 1 BaseCraft wrote for a
    /// 2-byte key up to 0.1.4 is still read.
    #[test]
    fn references_from_128_on() {
        assert_eq!(fref(127), hex("02017f"));
        assert_eq!(fref(128), hex("03028000"));
        assert_eq!(fref(158), hex("0302801e"));
        let p = parse_predicate(&hex("000301801e03028000")).unwrap();
        assert_eq!((p.left_field, p.right_field), (158, 128));
        assert_eq!(parse_predicate(&predicate_bytes(&p)).unwrap(), p);
    }

    #[test]
    fn sorted_relationship_round_trips() {
        // Written by FileMaker Pro 26: Clients (129) – Invoices (130),
        // right sorted by Amount (desc) and Day, left by Name; create and
        // delete on the right.
        let b = hex(
            "0403d000010403d00002000000020403d00002020103000102010002010000010001000000000403d0000202010400010201000201000001000000000000000000010403d0000102010700010201000201000001000000000000000000d1",
        );
        let mut r = Relationship::default();
        read_relationship(&mut r, &b);
        assert_eq!((r.left, r.right), (129, 130));
        use SortOrder::*;
        let k = SortKey::new;
        assert_eq!(r.right_sort, [k(130, 3, Descending), k(130, 4, Ascending)]);
        assert_eq!(r.left_sort, [k(129, 7, Ascending)]);
        assert!(r.right_cascade_create() && r.right_cascade_delete());
        assert!(!r.left_cascade_create() && !r.left_cascade_delete());
        assert_eq!(
            relationship_bytes(129, 130, &r.left_sort, &r.right_sort, 0xD1),
            b
        );
        // Unsorted, delete on the left.
        let b = hex("0403d000010403d00003000000000000000000000002");
        read_relationship(&mut r, &b);
        assert!(r.left_cascade_delete() && r.right_sort.is_empty());
        assert_eq!(relationship_bytes(129, 131, &[], &[], 2), b);
    }

    /// The five entries of FND-04 §2.9 and the reversed list of §2.9.1:
    /// value list, summary field and language are read and written back.
    #[test]
    fn every_part_of_a_sort_entry_round_trips() {
        for h in [
            "0403D00004 020106 0001 020100 020100 0001 020101 02 00000000",
            "0403D00004 020106 0001 020100 020100 0001 020101 01 00000000",
            "0403D00004 020107 0001 020100 020100 0001 00 01 00000000",
            "0403D00004 02010C 0001 020100 020100 0001 00 00 00000018",
            "0403D00004 02010E 0001 0403D00004 020110 0001 00 00 00000018",
        ] {
            let b = [vec![0, 0, 0, 1], hex(&h.replace(' ', ""))].concat();
            let (keys, rest) = parse_sort(&b).unwrap();
            assert_eq!((keys.len(), rest.len()), (1, 0), "{h}");
            assert_eq!(sort_bytes(&keys), b, "{h}");
        }
    }

    #[test]
    fn predicates_round_trip() {
        for (h, op) in [
            ("00020106020102", JoinOp::Equal),
            ("06020108020104", JoinOp::Cartesian),
            ("03020107020103", JoinOp::LessOrEqual),
        ] {
            let p = parse_predicate(&hex(h)).unwrap();
            assert_eq!(p.op, op);
            assert_eq!(predicate_bytes(&p), hex(h));
            assert_eq!(JoinOp::parse(op.symbol()), Some(op));
        }
    }
}
