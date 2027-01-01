//! SCH-01 v1.0: the table catalog, identifiers, names, and create /
//! rename / delete.
//!
//! - [`key_number`] / [`parse_key_number`]: the 1-, 2- and 3-byte key
//!   numbers (STO-04 v1.1 §2.5, SCH-01 §2.1); [`id_value`]: an identifier
//!   as a length byte then its key (`02 8002`).
//! - [`read_catalog`]: the table catalog `03/10` (or the occurrence catalog
//!   `03/11`, same structure): header, name index, order index, entries.
//! - [`check_name`]: the §2.3 rules, with FileMaker Pro's messages; the
//!   formula warning is a [`Name::warning`], not an error.
//! - [`collation_key`]: the name index key, with the REC-03c weights (🔸
//!   characters above U+FFFF keep a fallback key).
//! - [`create_table`] / [`rename_table`] / [`delete_table`]: the §2.5
//!   changes, as far as SCH-01 gives their bytes.
//!
//! What belongs to later milestones is written minimally, each choice
//! marked "chosen":
//! - the occurrence: SCH-04's ([`crate::occurrences`]), its definition
//!   `02` [`crate::occurrences::OccDef::new`] (this file, the table, the
//!   default box), newest first in the order index. No field-use node
//!   `03/11/01/0E/<table>` (SCH-04 v1.7 §2.9: FileMaker builds it at open;
//!   an empty one would be trusted as written, though the default fields
//!   have auto-enter values);
//! - the table subtree: its node marker and the 5 default fields of
//!   SCH-02 §2.6 ([`crate::fields::write_defaults`]);
//! - the layout (LAY): not written on create (SCH-01 gives no bytes). On
//!   rename, a layout entry `04/05/<id>` whose key `10` holds the old name
//!   is renamed (🔸 `10` as the name key is an analogy with `03/10/05`);
//! - `FB` of a new entry: `00000000`; `FC03` of a new object: not written;
//!   an existing `FB` / `FC03` is kept as stored;
//! - every node created gets its `80` marker (STO-03c §2.1).

use std::collections::BTreeMap;
use std::fmt;

use crate::stream::{EncodeError, FileError, FullKey, Key};
use crate::text::{char_count, decode_text, load_text, text_items};
use crate::tree::{ItemKey, ItemKind, scan_items, scan_under};
use crate::update::{self, Changes, Layout, UpdateError};

/// The first base table identifier (`BaseTableIDs`, §2.1).
pub const FIRST_TABLE_ID: u32 = 129;
/// The first table occurrence identifier (`TableIDs`, §2.1).
pub const FIRST_OCCURRENCE_ID: u32 = 1_065_089;
/// The table catalog `03/10`.
pub const TABLES: [u8; 2] = [0x03, 0x10];
/// The occurrence catalog `03/11`.
pub const OCCURRENCES: [u8; 2] = [0x03, 0x11];
/// Longest name (§2.3).
pub const NAME_MAX: usize = 100;

pub(crate) const HEADER: u8 = 0x01;
pub(crate) const ENTRIES: u8 = 0x05;
pub(crate) const LAST_ID: u8 = 0x00;
pub(crate) const COUNT: u8 = 0x04;
pub(crate) const NAME_INDEX: u8 = 0x01;
pub(crate) const ORDER_INDEX: u8 = 0x03;
pub(crate) const NAME: u8 = 0x10;
const COMMENT: u8 = 0x03;
const UID: u8 = 0xD8;
pub(crate) const FB: u8 = 0xFB;
const FC: u8 = 0xFC;
const LINK: u8 = 0x02;
const BASE_NODES: u8 = 0x0E;

/// The key number of `n` (STO-04 v1.1 §2.5): 0–127 one byte; up to
/// 16 511 two bytes `8000 + (n − 128)`; up to 16 512 + 3F FFFF three bytes
/// `C00000 + (n − 16 512)`. `None` beyond (🔸 SCH-01 §2.6).
pub fn key_number(n: u32) -> Option<Key> {
    match n {
        0..=127 => Some(vec![n as u8]),
        128..=16_511 => Some((0x8000 + (n - 128) as u16).to_be_bytes().to_vec()),
        _ if n - 16_512 <= 0x3F_FFFF => Some((0xC0_0000 + n - 16_512).to_be_bytes()[1..].to_vec()),
        _ => None,
    }
}

/// The number of a [`key_number`] key.
pub fn parse_key_number(k: &[u8]) -> Option<u32> {
    match *k {
        [a @ 0..=0x7F] => Some(u32::from(a)),
        [a @ 0x80..=0xBF, b] => Some(128 + (u32::from(a & 0x3F) << 8 | u32::from(b))),
        [a @ 0xC0..=0xFF, b, c] => {
            Some(16_512 + (u32::from(a & 0x3F) << 16 | u32::from(b) << 8 | u32::from(c)))
        }
        _ => None,
    }
}

/// An identifier as stored in header `00` and the indexes: a length byte,
/// then the key (`02 8002` = table 130).
pub fn id_value(n: u32) -> Option<Vec<u8>> {
    let k = key_number(n)?;
    Some([&[k.len() as u8][..], &k].concat())
}

/// The identifier of an [`id_value`].
pub fn parse_id_value(v: &[u8]) -> Option<u32> {
    match v.split_first() {
        Some((&n, k)) if usize::from(n) == k.len() => parse_key_number(k),
        _ => None,
    }
}

/// The name index key (§2.3): the *Français* weights of REC-03c (REC-03a
/// §2.5: the same weights), then `00 00 00`, case- and
/// accent-insensitive, and whether every weight is known.
///
/// 🔸 For a character the tables do not cover (above U+FFFF), chosen: each
/// UTF-16 unit of the lower-case character as its own weight. Such keys
/// stay case-insensitive and distinct per name, but FileMaker Pro will not
/// find them by name.
pub fn collation_key(name: &str) -> (Key, bool) {
    use crate::index::{Lang, weight_bytes};
    let (mut out, exact) = match weight_bytes(name, Lang::French) {
        Ok(k) => (k, true),
        Err(_) => {
            let mut out = Vec::with_capacity(2 * name.len() + 3);
            for c in name.chars() {
                match weight_bytes(c.encode_utf8(&mut [0; 4]), Lang::French) {
                    Ok(k) => out.extend(k),
                    Err(_) => c
                        .to_lowercase()
                        .flat_map(|l| l.encode_utf16(&mut [0; 2]).to_vec())
                        .for_each(|u| out.extend_from_slice(&u.to_be_bytes())),
                }
            }
            (out, false)
        }
    };
    out.extend_from_slice(&[0, 0, 0]);
    (out, exact)
}

/// A name refused by §2.3, with FileMaker Pro's message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NameError {
    Empty,
    TooLong,
    Taken,
}

impl NameError {
    pub fn message(self) -> &'static str {
        match self {
            Self::Empty => {
                "Vous devez indiquer un nom ne comportant pas plus de 100 caractères pour cet élément."
            }
            Self::TooLong => "La longueur du texte sélectionné est limitée à 100 caractère(s).",
            Self::Taken => "Ce nom est déjà utilisé. Veuillez indiquer un nom unique.",
        }
    }
}

impl fmt::Display for NameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.message())
    }
}

impl std::error::Error for NameError {}

/// The OK / Annuler warning of §2.3, verbatim.
pub const WARNING: &str = "Le nom sélectionné n'est pas aisément utilisable dans une formule de calcul car il • contient : + - * / ^ & = ≠ < > ? ? ( , ; ) [ ] \" : $ } • contient AND, OR, XOR, NOT • commence par un chiffre ou un point • porte le même nom qu'une fonction, un paramètre ou un mot-clé. Continuer quand même ?";

/// An accepted name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Name {
    /// The name as stored.
    pub name: String,
    /// [`WARNING`] applies: the caller asks OK / Annuler.
    pub warning: bool,
}

/// 🔸 The warning characters: the message's list and `\` (observed), with
/// `≤ ≥` chosen for its `? ?`. `{`, `.`, `%`, `'`, `|` do not warn.
const WARN_CHARS: &str = "+-*/^&=≠<>≤≥(,;)[]\":$}\\";

/// Whether `name` gets [`WARNING`]: a [`WARN_CHARS`] character, a word
/// AND / OR / XOR / NOT (chosen: space-separated, any case), or a leading
/// digit or period. Function names (`Abs`, `Get`) did not warn.
pub fn warns(name: &str) -> bool {
    name.chars().any(|c| WARN_CHARS.contains(c))
        || name.starts_with(|c: char| c.is_ascii_digit() || c == '.')
        || name.split(' ').any(|w| {
            ["AND", "OR", "XOR", "NOT"]
                .iter()
                .any(|k| w.eq_ignore_ascii_case(k))
        })
}

/// §2.3: cut at the first line break (CR or LF), tab → space, spaces at
/// both ends removed; then 1–100 characters (chosen: UTF-16 units, as
/// STO-04 counts), and unique among `taken` case-insensitively (chosen:
/// Unicode lower case; equal [`collation_key`]s also clash).
pub fn check_name<'a>(
    name: &str,
    taken: impl IntoIterator<Item = &'a str>,
) -> Result<Name, NameError> {
    let cut = name.split(['\r', '\n']).next().unwrap_or("");
    let name = cut.replace('\t', " ").trim_matches(' ').to_string();
    match char_count(&name) {
        0 => return Err(NameError::Empty),
        n if n > NAME_MAX => return Err(NameError::TooLong),
        _ => {}
    }
    let (lower, key) = (name.to_lowercase(), collation_key(&name).0);
    if taken
        .into_iter()
        .any(|t| t.to_lowercase() == lower || collation_key(t).0 == key)
    {
        return Err(NameError::Taken);
    }
    Ok(Name {
        warning: warns(&name),
        name,
    })
}

/// The `FC…` group of §2.4.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Meta {
    /// `FC`: this count as an [`id_value`], as in a record (STO-04 §2.5:
    /// `02 80AC` = 300; 🔸 above 127 not observed on schema objects).
    pub count: Option<u32>,
    /// `FC01`: the OS user name.
    pub user: Option<String>,
    /// `FC02`: the account name.
    pub account: Option<String>,
    /// `FC03`: 9 bytes, opaque (🔸 probably a time).
    pub fc03: Option<Vec<u8>>,
}

/// Who makes a change: written to `FC01` and `FC02`.
#[derive(Debug, Clone, Copy)]
pub struct Author<'a> {
    pub user: &'a str,
    pub account: &'a str,
}

/// One catalog entry `05/<id>`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Entry {
    pub id: u32,
    /// `10`; empty when absent or not text.
    pub name: String,
    /// `03`, tables only (SCH-01 v1.1); empty when absent.
    pub comment: String,
    /// `D8`, 16 bytes (🔸 format).
    pub uid: Option<Vec<u8>>,
    /// `FB`, 4 bytes, opaque.
    pub fb: Option<Vec<u8>>,
    /// `02`, occurrences only, raw: [`crate::occurrences::OccDef`].
    pub link: Option<Vec<u8>>,
    pub meta: Meta,
}

/// A catalog (`03/10` or `03/11`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Catalog {
    /// Header `00`.
    pub last_id: Option<u32>,
    /// Header `04`.
    pub count: u32,
    /// Header `01`: collation key → id.
    pub names: BTreeMap<Key, u32>,
    /// Header `03`: position → id.
    pub order: BTreeMap<u32, u32>,
    /// Header `D8`.
    pub uid: Option<Vec<u8>>,
    pub meta: Meta,
    /// `05/<id>`, by id.
    pub entries: BTreeMap<u32, Entry>,
}

impl Catalog {
    /// The entries in order-index order (§2.7 reader), then any entry the
    /// order index does not name, by id.
    pub fn list(&self) -> Vec<&Entry> {
        let mut out: Vec<&Entry> = self
            .order
            .values()
            .filter_map(|id| self.entries.get(id))
            .collect();
        out.extend(
            self.entries
                .values()
                .filter(|e| !self.order.values().any(|&i| i == e.id)),
        );
        out
    }

    /// The entry named `name` exactly.
    pub fn named(&self, name: &str) -> Option<&Entry> {
        self.entries.values().find(|e| e.name == name)
    }
}

pub type Items = BTreeMap<ItemKey, Vec<u8>>;

pub(crate) fn path(segs: &[&[u8]]) -> FullKey {
    segs.iter().map(|s| s.to_vec()).collect()
}

pub(crate) fn join(base: &[Key], rest: &[&[u8]]) -> FullKey {
    base.iter()
        .cloned()
        .chain(rest.iter().map(|s| s.to_vec()))
        .collect()
}

pub(crate) fn get(m: &Items, full: FullKey) -> Option<&Vec<u8>> {
    m.get(&ItemKey::value(full))
}

/// The items of `m` under `prefix`, in order: a range of the map, not a
/// scan of every item (a field catalog of a hundred fields would be read
/// a hundred times).
pub(crate) fn under<'a>(
    m: &'a Items,
    prefix: &'a [Key],
) -> impl Iterator<Item = (&'a ItemKey, &'a Vec<u8>)> {
    m.range(ItemKey::marker(prefix.to_vec())..)
        .take_while(move |(k, _)| k.full.starts_with(prefix))
}

/// The text at full key `at`: a direct value, or a node, whose pieces are
/// joined in key order whatever their length; the header `00` may be
/// missing (SCH-02 §2.8, N01–N03).
pub(crate) fn get_text(m: &Items, at: &[Key]) -> Option<String> {
    if let Some(v) = get(m, at.to_vec()) {
        return decode_text(v).ok();
    }
    let mut header = None;
    let mut pieces: BTreeMap<u32, &Vec<u8>> = BTreeMap::new();
    for (k, v) in
        under(m, at).filter(|(k, _)| k.kind == ItemKind::Value && k.full.len() == at.len() + 1)
    {
        match parse_key_number(&k.full[at.len()]) {
            Some(0) => header = Some(v.as_slice()),
            Some(n) => drop(pieces.insert(n, v)),
            None => {}
        }
    }
    if pieces.is_empty() {
        return None;
    }
    let data: Vec<u8> = pieces.into_values().flatten().copied().collect();
    load_text(header, &data).ok()
}

/// Removes every item at `prefix` or below it.
pub(crate) fn remove_under(m: &mut Items, prefix: &[Key]) {
    let gone: Vec<ItemKey> = under(m, prefix).map(|(k, _)| k.clone()).collect();
    for k in &gone {
        m.remove(k);
    }
}

pub(crate) fn set_text(m: &mut Items, at: &[Key], text: &str) -> Result<(), EncodeError> {
    remove_under(m, at);
    if !text.is_empty() {
        m.extend(text_items(at, text)?);
    }
    Ok(())
}

pub(crate) fn marker(m: &mut Items, at: &[Key]) {
    m.insert(ItemKey::marker(at.to_vec()), vec![]);
}

pub(crate) fn read_meta(m: &Items, at: &[Key]) -> Meta {
    Meta {
        // `01 80`…`01 FF`: what BaseCraft wrote from 128 on before.
        count: get(m, join(at, &[&[FC]])).and_then(|v| match **v {
            [1, c] => Some(u32::from(c)),
            _ => parse_id_value(v),
        }),
        user: get_text(m, &join(at, &[&[FC, 1]])),
        account: get_text(m, &join(at, &[&[FC, 2]])),
        fc03: get(m, join(at, &[&[FC, 3]])).cloned(),
    }
}

/// §2.4 on a modification: count + 1 (1 when absent), user and account
/// written, `FC03` kept.
pub(crate) fn touch(m: &mut Items, at: &[Key], who: Author<'_>) -> Result<(), EncodeError> {
    let count = read_meta(m, at).count.map_or(1, |c| c.saturating_add(1));
    // At the last count a key number holds, the value stays.
    if let Some(v) = id_value(count) {
        m.insert(ItemKey::value(join(at, &[&[FC]])), v);
    }
    set_text(m, &join(at, &[&[FC, 1]]), who.user)?;
    set_text(m, &join(at, &[&[FC, 2]]), who.account)
}

/// `03/10` or `03/11` as a key path.
pub(crate) fn base(cat: &[u8; 2]) -> Vec<Key> {
    vec![vec![cat[0]], vec![cat[1]]]
}

/// The catalog at `base` (`03/10`, `03/11`, or a field catalog `t/03`).
pub(crate) fn read_cat(m: &Items, base: &[Key]) -> Catalog {
    let h = join(base, &[&[HEADER]]);
    let index = |k: u8| -> Vec<(Key, u32)> {
        m.iter()
            .filter(|(i, _)| i.kind == ItemKind::Value && i.full.len() == h.len() + 2)
            .filter(|(i, _)| i.full.starts_with(&h) && i.full[h.len()] == [k])
            .filter_map(|(i, v)| Some((i.full[h.len() + 1].clone(), parse_id_value(v)?)))
            .collect()
    };
    let e = join(base, &[&[ENTRIES]]);
    let mut entries = BTreeMap::new();
    for k in m
        .keys()
        .filter(|k| k.full.len() > e.len() && k.full.starts_with(&e))
    {
        let Some(id) = parse_key_number(&k.full[e.len()]) else {
            continue;
        };
        if entries.contains_key(&id) {
            continue;
        }
        let at = &k.full[..=e.len()];
        entries.insert(
            id,
            Entry {
                id,
                name: get_text(m, &join(at, &[&[NAME]])).unwrap_or_default(),
                comment: get_text(m, &join(at, &[&[COMMENT]])).unwrap_or_default(),
                uid: get(m, join(at, &[&[UID]])).cloned(),
                fb: get(m, join(at, &[&[FB]])).cloned(),
                link: get(m, join(at, &[&[LINK]])).cloned(),
                meta: read_meta(m, at),
            },
        );
    }
    Catalog {
        last_id: get(m, join(&h, &[&[LAST_ID]])).and_then(|v| parse_id_value(v)),
        count: get(m, join(&h, &[&[COUNT]]))
            .and_then(|v| Some(u32::from_be_bytes(v.as_slice().try_into().ok()?)))
            .unwrap_or(0),
        names: index(NAME_INDEX).into_iter().collect(),
        order: index(ORDER_INDEX)
            .into_iter()
            .filter_map(|(k, id)| Some((u32::from_be_bytes(k.as_slice().try_into().ok()?), id)))
            .collect(),
        uid: get(m, join(&h, &[&[UID]])).cloned(),
        meta: read_meta(m, &h),
        entries,
    }
}

pub(crate) fn items(file: &[u8]) -> Result<Items, FileError> {
    Ok(scan_items(file)?.into_iter().collect())
}

/// The items under `prefix` only, found through the index: a reader of
/// one catalog does not decode a large file's every record.
pub(crate) fn items_under(file: &[u8], prefix: &[Key]) -> Result<Items, FileError> {
    Ok(scan_under(file, prefix)?.into_iter().collect())
}

/// Reads catalog `cat` ([`TABLES`] or [`OCCURRENCES`]).
pub fn read_catalog(file: &[u8], cat: &[u8; 2]) -> Result<Catalog, FileError> {
    let b = base(cat);
    Ok(read_cat(&items_under(file, &b)?, &b))
}

/// Why a table operation failed. The file is then unchanged, except for
/// [`TableError::Update`] (🔸 a failed write in the middle, STO-05).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TableError {
    Name(NameError),
    /// No table with this id.
    NotFound(u32),
    /// The next id has no key form (§2.6).
    NoId,
    File(FileError),
    Encode(EncodeError),
    Update(UpdateError),
}

impl fmt::Display for TableError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Name(e) => e.fmt(f),
            Self::NotFound(id) => write!(f, "no table {id}"),
            Self::NoId => f.write_str("no identifier left"),
            Self::File(e) => e.fmt(f),
            Self::Encode(e) => e.fmt(f),
            Self::Update(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for TableError {}

impl From<NameError> for TableError {
    fn from(e: NameError) -> Self {
        Self::Name(e)
    }
}
impl From<FileError> for TableError {
    fn from(e: FileError) -> Self {
        Self::File(e)
    }
}
impl From<EncodeError> for TableError {
    fn from(e: EncodeError) -> Self {
        Self::Encode(e)
    }
}
impl From<UpdateError> for TableError {
    fn from(e: UpdateError) -> Self {
        Self::Update(e)
    }
}

/// A new 16-byte `D8` (🔸 format; chosen: random, UUID version 4 bits),
/// from std's randomly keyed hasher.
pub(crate) fn new_uid() -> Vec<u8> {
    use std::hash::{BuildHasher, Hasher};
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    let t = fmlocale::unix_now().as_nanos();
    let mut out = Vec::with_capacity(16);
    for _ in 0..2 {
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u64(N.fetch_add(1, Ordering::Relaxed));
        h.write_u128(t);
        out.extend_from_slice(&h.finish().to_be_bytes());
    }
    // Bytes 6-7 are little-endian (REC-01 §2.8): the version is in byte 7.
    out[7] = out[7] & 0x0F | 0x40;
    out[8] = out[8] & 0x3F | 0x80;
    out
}

/// Adds an entry named `name` to catalog `cat` (§2.7 writer): id = header
/// `00` + 1 (or `first`), `00` and `04` updated, both index entries (the
/// lowest free position), the entry with name, new `D8`, `fb` if any and
/// metadata, the header metadata touched. Returns the id and the entry
/// path.
pub(crate) fn add_entry(
    m: &mut Items,
    cat: &[Key],
    first: u32,
    name: &str,
    fb: Option<&[u8]>,
    who: Author<'_>,
) -> Result<(u32, FullKey), TableError> {
    let c = read_cat(m, cat);
    let id = c
        .last_id
        .into_iter()
        .chain(c.entries.keys().copied())
        .max()
        .map_or(Some(first), |n| n.checked_add(1).map(|n| n.max(first)))
        .ok_or(TableError::NoId)?;
    let (key, idv) = key_number(id).zip(id_value(id)).ok_or(TableError::NoId)?;
    let h = join(cat, &[&[HEADER]]);
    marker(m, &h);
    for k in [NAME_INDEX, ORDER_INDEX] {
        marker(m, &join(&h, &[&[k]]));
    }
    if c.uid.is_none() {
        m.insert(ItemKey::value(join(&h, &[&[UID]])), new_uid());
    }
    m.insert(ItemKey::value(join(&h, &[&[LAST_ID]])), idv.clone());
    m.insert(
        ItemKey::value(join(&h, &[&[COUNT]])),
        (c.count + 1).to_be_bytes().to_vec(),
    );
    let ck = collation_key(name).0;
    m.insert(ItemKey::value(join(&h, &[&[NAME_INDEX], &ck])), idv.clone());
    let pos = (1..).find(|p| !c.order.contains_key(p)).unwrap_or(1u32);
    m.insert(
        ItemKey::value(join(&h, &[&[ORDER_INDEX], &pos.to_be_bytes()])),
        idv,
    );
    touch(m, &h, who)?;
    let e = join(cat, &[&[ENTRIES], &key]);
    marker(m, &e);
    set_text(m, &join(&e, &[&[NAME]]), name)?;
    m.insert(ItemKey::value(join(&e, &[&[UID]])), new_uid());
    if let Some(fb) = fb {
        m.insert(ItemKey::value(join(&e, &[&[FB]])), fb.to_vec());
    }
    touch(m, &e, who)?;
    Ok((id, e))
}

/// Removes the entries of index `ix` that give the identifier `idv`: by
/// value, since FileMaker's key of an accented name is not
/// [`collation_key`]'s (it has accent weights).
pub(crate) fn unindex(m: &mut Items, ix: &[Key], idv: &[u8]) {
    m.retain(|i, v| {
        !(i.kind == ItemKind::Value
            && i.full.len() == ix.len() + 1
            && i.full.starts_with(ix)
            && v == idv)
    });
}

/// Renames entry `id` of `cat`: `10`, its metadata, and its name index key.
pub(crate) fn rename_entry(
    m: &mut Items,
    cat: &[Key],
    id: u32,
    new: &str,
    who: Author<'_>,
) -> Result<(), TableError> {
    let key = key_number(id).ok_or(TableError::NoId)?;
    let h = join(cat, &[&[HEADER]]);
    let e = join(cat, &[&[ENTRIES], &key]);
    set_text(m, &join(&e, &[&[NAME]]), new)?;
    touch(m, &e, who)?;
    let idv = id_value(id).ok_or(TableError::NoId)?;
    unindex(m, &join(&h, &[&[NAME_INDEX]]), &idv);
    m.insert(
        ItemKey::value(join(&h, &[&[NAME_INDEX], &collation_key(new).0])),
        idv,
    );
    touch(m, &h, who)?;
    Ok(())
}

/// Applies `after` to `file` in one write ([`apply`]): deletes what
/// `before` has and `after` does not, puts what is new or changed.
pub(crate) fn commit(
    file: &mut Vec<u8>,
    before: &Items,
    after: &Items,
    layout: Layout,
) -> Result<(), UpdateError> {
    let mut changes: Changes = before
        .keys()
        .filter(|k| !after.contains_key(*k))
        .map(|k| (k.clone(), None))
        .collect();
    for (k, v) in after {
        if before.get(k) != Some(v) {
            changes.insert(k.clone(), Some(v.clone()));
        }
    }
    update::commit(file, &changes, layout)?;
    Ok(())
}

/// What [`create_table`] made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Created {
    /// The base table id (`BaseTableIDs`).
    pub id: u32,
    /// Its occurrence id (`TableIDs`).
    pub occurrence: u32,
    /// The stored name (§2.3) and whether [`WARNING`] applied.
    pub name: Name,
}

/// Creates table `name` (§2.5 D01, §2.7): checks the name ([`check_name`]:
/// a warning does not stop it, the caller has asked OK), adds the catalog
/// entry and indexes, an occurrence of the same name (chosen: ` 2`, ` 3`, …
/// appended if an occurrence already has it) and the table subtree's
/// marker with the 5 default fields (SCH-02). See the module
/// notes for what is not written.
pub fn create_table(
    file: &mut Vec<u8>,
    name: &str,
    who: Author<'_>,
    layout: Layout,
) -> Result<Created, TableError> {
    create_table_in(file, name, who, layout, fmlocale::fr_fr())
}

/// [`create_table`] in a file of locale `locale`: the default fields take
/// its index language (LOC-02 §2.3; 🔸 for a table after the first).
pub fn create_table_in(
    file: &mut Vec<u8>,
    name: &str,
    who: Author<'_>,
    layout: Layout,
    locale: &fmlocale::LocaleElements,
) -> Result<Created, TableError> {
    let before = items(file)?;
    let mut m = before.clone();
    let tables = read_cat(&m, &base(&TABLES));
    let name = check_name(name, tables.entries.values().map(|e| e.name.as_str()))?;
    let (id, _) = add_entry(
        &mut m,
        &base(&TABLES),
        FIRST_TABLE_ID,
        &name.name,
        Some(&[0; 4]),
        who,
    )?;
    let occs = read_cat(&m, &base(&OCCURRENCES));
    let taken = |n: &str| {
        occs.entries
            .values()
            .any(|e| e.name.to_lowercase() == n.to_lowercase())
    };
    let occ_name = (1..)
        .map(|i| match i {
            1 => name.name.clone(),
            _ => format!("{} {i}", name.name),
        })
        .find(|n| !taken(n))
        .unwrap_or_default();
    let def = crate::occurrences::OccDef::new(0, id);
    let occurrence =
        crate::occurrences::add_occurrence(&mut m, &occ_name, &def, who).map_err(|e| match e {
            crate::occurrences::GraphError::Table(e) => e,
            _ => TableError::NoId,
        })?;
    let key = key_number(id).ok_or(TableError::NoId)?;
    marker(&mut m, std::slice::from_ref(&key));
    let lang = crate::options::IndexLang::from_code(fmlocale::default_index_language(locale));
    crate::fields::write_defaults(&mut m, &key, who, lang)?;
    commit(file, &before, &m, layout)?;
    Ok(Created {
        id,
        occurrence,
        name,
    })
}

/// Renames table `id` (§2.5 D02): its name, count and name index key; the
/// occurrence whose name is the old name exactly, unless another occurrence
/// has the new one (chosen); and the layouts `04/05/<id>` whose `10` is the
/// old name (🔸, see the module notes). The id does not change. A name
/// identical to the current one changes nothing (chosen).
pub fn rename_table(
    file: &mut Vec<u8>,
    id: u32,
    name: &str,
    who: Author<'_>,
    layout: Layout,
) -> Result<Name, TableError> {
    let before = items(file)?;
    let mut m = before.clone();
    let tables = read_cat(&m, &base(&TABLES));
    let old = tables
        .entries
        .get(&id)
        .ok_or(TableError::NotFound(id))?
        .name
        .clone();
    let new = check_name(
        name,
        tables
            .entries
            .values()
            .filter(|e| e.id != id)
            .map(|e| e.name.as_str()),
    )?;
    if new.name == old {
        return Ok(new);
    }
    rename_entry(&mut m, &base(&TABLES), id, &new.name, who)?;
    let occs = read_cat(&m, &base(&OCCURRENCES));
    let clash = occs
        .entries
        .values()
        .any(|e| e.name != old && e.name.to_lowercase() == new.name.to_lowercase());
    if let (Some(o), false) = (occs.named(&old), clash) {
        rename_entry(&mut m, &base(&OCCURRENCES), o.id, &new.name, who)?;
    }
    let lay = path(&[&[0x04], &[0x05]]);
    let layouts: Vec<FullKey> = m
        .keys()
        .filter(|k| k.full.len() == lay.len() + 2 && k.full.starts_with(&lay))
        .filter(|k| k.full[lay.len() + 1] == [NAME])
        .map(|k| k.full[..=lay.len()].to_vec())
        .collect();
    for at in layouts {
        if get_text(&m, &join(&at, &[&[NAME]])).as_deref() == Some(&old) {
            set_text(&mut m, &join(&at, &[&[NAME]]), &new.name)?;
            touch(&mut m, &at, who)?;
        }
    }
    commit(file, &before, &m, layout)?;
    Ok(new)
}

/// Deletes table `id` (§2.5 D03), keeping its occurrences (the default
/// choice; deleting them belongs to SCH-04): removes its catalog entry, its
/// index entries, the node `03/11/01/0E/<table>` and the table subtree;
/// `04` − 1, `00` kept; the header metadata touched.
pub fn delete_table(
    file: &mut Vec<u8>,
    id: u32,
    who: Author<'_>,
    layout: Layout,
) -> Result<(), TableError> {
    let before = items(file)?;
    let mut m = before.clone();
    let c = read_cat(&m, &base(&TABLES));
    if !c.entries.contains_key(&id) {
        return Err(TableError::NotFound(id));
    }
    let (key, idv) = key_number(id).zip(id_value(id)).ok_or(TableError::NoId)?;
    let h = path(&[&TABLES[..1], &TABLES[1..], &[HEADER]]);
    unindex(&mut m, &join(&h, &[&[NAME_INDEX]]), &idv);
    // The order index closes up (REC-01 §2.8).
    let ix = join(&h, &[&[ORDER_INDEX]]);
    let had = m.contains_key(&ItemKey::marker(ix.clone()));
    remove_under(&mut m, &ix);
    if had {
        marker(&mut m, &ix);
    }
    for (pos, i) in (1u32..).zip(c.order.values().filter(|i| **i != id)) {
        let v = id_value(*i).ok_or(TableError::NoId)?;
        m.insert(ItemKey::value(join(&ix, &[&pos.to_be_bytes()])), v);
    }
    remove_under(
        &mut m,
        &path(&[&TABLES[..1], &TABLES[1..], &[ENTRIES], &key]),
    );
    remove_under(
        &mut m,
        &path(&[&[0x03], &[0x11], &[HEADER], &[BASE_NODES], &key]),
    );
    remove_under(&mut m, std::slice::from_ref(&key));
    m.insert(
        ItemKey::value(join(&h, &[&[COUNT]])),
        c.count.saturating_sub(1).to_be_bytes().to_vec(),
    );
    touch(&mut m, &h, who)?;
    let oh = path(&[&OCCURRENCES[..1], &OCCURRENCES[1..], &[HEADER]]);
    if m.keys().any(|k| k.full.starts_with(&oh)) {
        touch(&mut m, &oh, who)?;
    }
    commit(file, &before, &m, layout)?;
    Ok(())
}
