//! SCH-08 v1.1: custom menus (catalogue `41`) and menu sets (catalogue
//! `40`), the menu bar they give, and `Get ( CustomMenuSetName )`.
//!
//! - [`read_menus`] / [`create_menu`] / [`add_menu_item`] /
//!   [`remove_menu_item`]: `41/05/<id>` (`10` name, `03` comment, `01`
//!   title calculation, `02` options, `05/<n>` item sub-nodes, `07` the
//!   37-byte item table). Ids 1–24 are the [`STANDARD_MENUS`].
//! - [`read_menu_sets`] / [`create_menu_set`]: `40/05/<id>` (`10`, `03`,
//!   `07` the ordered menus). Id 1 is the standard set.
//! - [`name_key`]: the name index key of both catalogues.
//! - [`menu_bar`]: the modelled bar of a set (§2.2), [`custom_menu_set_name`].
//! - The layout's set (field 3) is [`crate::layouts::LayoutEntry::menu_set`]
//!   and [`crate::layouts::set_layout_menu_set`]; 0 is the file's default
//!   set ([`read_default_set`] / [`write_default_set`], key `40/01/18`,
//!   v1.1 §2.4), resolved by [`layout_set`].
//!
//! Choices, each 🔸 or silent in the spec:
//! - header: `01` name index, `03` keyed by the id (4 bytes), `04` = the
//!   last id (4 bytes, as the spec says; it equalled the count in every
//!   sample), `07/<id 4 bytes>` empty; no `00`; the standard entries 1–24
//!   and set 1 are not written to a file that lacks them;
//! - name index key: `0301`, the REC-03c *Français* weights of the name,
//!   `0302`, then `00 00 00` as SCH-01's keys (the spec's `0000…`);
//! - a calculation node is `04` = `01 00`, `05`, `06` (as SCR-01);
//! - every item gets a sub-node with `25` (*Installer si*, given or `1`),
//!   a separator too; `05/00` is the item count; item sub-node numbers
//!   above 127 are refused (the 37-byte link has room for a 1-byte key);
//! - an entry gets a new `D8` and its `FC` metadata, as other catalogues;
//! - menu names are checked as table names (SCH-01 §2.3) among the
//!   custom menus, set names among the custom sets;
//! - the bar: *Outils* goes before the first *Fenêtre* (its place in the
//!   standard bar), else last, and only with `full_access`; *Quitter*
//!   (Ctrl+Q) ends the first menu unless a menu is titled *Fichier*; menu
//!   modes and a menu-level *Installer si* are not modelled.

use std::collections::BTreeMap;

use crate::occurrences::{lp, take_lp};
use crate::scripts::{Calc, ScriptError, read_cut, write_cut};
use crate::stream::{FullKey, Key};
use crate::tables::{
    Author, ENTRIES, HEADER, Items, Meta, NAME, NAME_INDEX, ORDER_INDEX, TableError, check_name,
    collation_key, commit, get, get_text, id_value, items, join, key_number, marker,
    parse_key_number, read_meta, remove_under, set_text, touch,
};
use crate::text::decode_text;
use crate::tree::ItemKey;
use crate::update::Layout;

/// The menu catalogue `41`.
pub const MENUS: u8 = 0x41;
/// The menu set catalogue `40`.
pub const MENU_SETS: u8 = 0x40;
/// The id of the first custom menu.
pub const FIRST_MENU: u32 = 25;
/// Set 1: *[Menus FileMaker standard]*.
pub const STANDARD_SET: u32 = 1;
/// Its name as the dialogs show it.
pub const STANDARD_SET_NAME: &str = "[Menus FileMaker standard]";
/// The standard menus, ids 1–24 (§2.3), French: the application
/// language's names (LOC-02 §2.4, [`crate::applang`]).
pub const STANDARD_MENUS: [&str; 24] = [
    "Format",
    "Scripts",
    "Fenêtre",
    "Ouvrir fichiers récents",
    "Importer des enregistrements",
    "Enregistrer/Envoyer en",
    "Activer le modèle",
    "Alignement",
    "Gérer",
    "Rechercher et remplacer",
    "Police",
    "Interligne",
    "Partage",
    "Activer la requête",
    "Activer l'enregistrement",
    "Afficher la fenêtre",
    "Corps",
    "Orthographe",
    "Style",
    "Couleur",
    "Recherches enregistrées",
    "Envoyer",
    "Favoris",
    "Hôtes",
];
/// *Copier* (*Edition*), the only command id observed.
pub const COPY: u32 = 0x0000_E122;
/// 🔸 Key `02` of the test menu (*Prévisualisation* unchecked).
pub const OPTIONS_OBSERVED: [u8; 8] = [0, 0, 0, 0, 0, 0, 0, 0x1F];
/// Bytes per item of the table `07`.
pub const ITEM_LEN: usize = 37;

const TITLE: u8 = 0x01;
const OPTIONS: u8 = 0x02;
const COMMENT: u8 = 0x03;
const LAST_ID: u8 = 0x04;
const SUBNODES: u8 = 0x05;
const TABLE: u8 = 0x07;
const PRESENT: u8 = 0x07;
const ITEM_NAME: u8 = 0x10;
const INSTALL: u8 = 0x25;
const UID: u8 = 0xD8;

/// A standard command: its id, default item name (`&` before the access
/// key) and shortcut. 🔸 Only *Copier* is known.
pub fn command_info(command: u32) -> Option<(&'static str, &'static str)> {
    (command == COPY).then_some(("Copi&er", "Ctrl+C"))
}

/// The name index key of catalogues `40` and `41` (§2.3).
pub fn name_key(name: &str) -> Key {
    let ck = collation_key(name).0;
    [&[3, 1][..], &ck[..ck.len() - 3], &[3, 2, 0, 0, 0]].concat()
}

// ---------------------------------------------------------------- items

/// One item: its 37 bytes as stored, and its sub-node's calculations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub bytes: [u8; ITEM_LEN],
    /// `05/<n>/10`: the name, when overridden.
    pub name: Option<Calc>,
    /// `05/<n>/25`: *Installer si*.
    pub install: Option<Calc>,
}

impl Item {
    /// A new item's bytes (§2.3): `sub` is its sub-node number.
    fn build(separator: bool, command: u32, overridden: bool, sub: u32) -> Option<[u8; ITEM_LEN]> {
        let mut b = [0u8; ITEM_LEN];
        b[0] = if separator { 0x80 } else { 0 };
        b[3] = 0x40 | u8::from(overridden);
        b[4..8].copy_from_slice(&command.to_be_bytes());
        b[13] = 1;
        b[19] = 0x40;
        let l = lp(sub).filter(|l| l.len() == 3)?;
        b[20..23].copy_from_slice(&l);
        b[23..25].copy_from_slice(&[2, 1]);
        Some(b)
    }
    pub fn separator(&self) -> bool {
        self.bytes[0] & 0x80 != 0
    }
    pub fn overridden(&self) -> bool {
        self.bytes[3] & 1 != 0
    }
    /// Bytes 4–7; 0 for none.
    pub fn command(&self) -> u32 {
        u32::from_be_bytes([self.bytes[4], self.bytes[5], self.bytes[6], self.bytes[7]])
    }
    /// The sub-node of bytes 19–24.
    pub fn sub_node(&self) -> Option<u32> {
        take_lp(&self.bytes[20..23]).map(|(n, _)| n)
    }
}

/// A new item for [`add_menu_item`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NewItem {
    Separator,
    /// A command (0 = none) and an overriding name calculation.
    Command {
        command: u32,
        name: Option<Calc>,
    },
}

/// One menu `41/05/<id>`, or a standard one (`standard`, nothing stored).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Menu {
    pub id: u32,
    pub standard: bool,
    /// `10`.
    pub name: String,
    /// `03`.
    pub comment: String,
    /// `01`: *Ignorer le titre*.
    pub title: Option<Calc>,
    /// `02`, 8 bytes as stored (🔸).
    pub options: Option<Vec<u8>>,
    /// `07` with each item's sub-node.
    pub items: Vec<Item>,
    pub uid: Option<Vec<u8>>,
    pub meta: Meta,
}

/// One set `40/05/<id>`, or the standard set (`standard`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MenuSet {
    pub id: u32,
    pub standard: bool,
    pub name: String,
    pub comment: String,
    /// `07`: the menu ids, in order.
    pub menus: Vec<u32>,
    pub uid: Option<Vec<u8>>,
    pub meta: Meta,
}

fn malformed(w: &'static str) -> ScriptError {
    ScriptError::Malformed(w)
}

fn base(cat: u8) -> Vec<Key> {
    vec![vec![cat]]
}

fn entry(cat: u8, id: u32) -> Result<FullKey, ScriptError> {
    let k = key_number(id).ok_or(TableError::NoId)?;
    Ok(join(&base(cat), &[&[ENTRIES], &k]))
}

/// The ids under `cat/05`.
fn ids(m: &Items, cat: u8) -> Vec<u32> {
    let e = join(&base(cat), &[&[ENTRIES]]);
    let mut out: Vec<u32> = m
        .keys()
        .filter(|k| k.full.len() > e.len() && k.full.starts_with(&e))
        .filter_map(|k| parse_key_number(&k.full[e.len()]))
        .collect();
    out.sort_unstable();
    out.dedup();
    out
}

fn calc_at(m: &Items, at: &[Key]) -> Option<Calc> {
    Some(Calc {
        source: get(m, join(at, &[&[0x05]]))?.clone(),
        exec: get(m, join(at, &[&[0x06]])).cloned().unwrap_or_default(),
    })
}

fn put_calc(m: &mut Items, at: &[Key], c: &Calc) {
    remove_under(m, at);
    marker(m, at);
    m.insert(ItemKey::value(join(at, &[&[0x04]])), vec![1, 0]);
    m.insert(ItemKey::value(join(at, &[&[0x05]])), c.source.clone());
    m.insert(ItemKey::value(join(at, &[&[0x06]])), c.exec.clone());
}

/// The table `07`: 2-byte count, 37 bytes each.
fn parse_table(b: &[u8]) -> Option<Vec<[u8; ITEM_LEN]>> {
    let (n, r) = b.split_first_chunk::<2>()?;
    let n = usize::from(u16::from_be_bytes(*n));
    (r.len() == n * ITEM_LEN).then(|| r.as_chunks::<ITEM_LEN>().0.to_vec())
}

fn menu_at(m: &Items, id: u32, e: &[Key]) -> Result<Menu, ScriptError> {
    let text = |k: u8| get_text(m, &join(e, &[&[k]])).unwrap_or_default();
    let table = match read_cut(m, &join(e, &[&[TABLE]]))? {
        Some(b) => parse_table(&b).ok_or(malformed("menu item table"))?,
        None => Vec::new(),
    };
    let items = table
        .into_iter()
        .map(|bytes| {
            let mut it = Item {
                bytes,
                name: None,
                install: None,
            };
            if let Some(k) = it.sub_node().and_then(key_number) {
                let s = join(e, &[&[SUBNODES], &k]);
                it.name = calc_at(m, &join(&s, &[&[ITEM_NAME]]));
                it.install = calc_at(m, &join(&s, &[&[INSTALL]]));
            }
            it
        })
        .collect();
    Ok(Menu {
        id,
        standard: false,
        name: text(NAME),
        comment: text(COMMENT),
        title: calc_at(m, &join(e, &[&[TITLE]])),
        options: get(m, join(e, &[&[OPTIONS]])).cloned(),
        items,
        uid: get(m, join(e, &[&[UID]])).cloned(),
        meta: read_meta(m, e),
    })
}

fn menus_of(m: &Items) -> Result<BTreeMap<u32, Menu>, ScriptError> {
    let mut out: BTreeMap<u32, Menu> = (1..)
        .zip(crate::applang::current().standard_menus)
        .map(|(id, name)| {
            let menu = Menu {
                id,
                standard: true,
                name: name.to_string(),
                ..Menu::default()
            };
            (id, menu)
        })
        .collect();
    for id in ids(m, MENUS).into_iter().filter(|&id| id >= FIRST_MENU) {
        out.insert(id, menu_at(m, id, &entry(MENUS, id)?)?);
    }
    Ok(out)
}

/// Every menu, the standard ones (1–24) included, by id.
pub fn read_menus(file: &[u8]) -> Result<BTreeMap<u32, Menu>, ScriptError> {
    menus_of(&items(file)?)
}

fn sets_of(m: &Items) -> Result<BTreeMap<u32, MenuSet>, ScriptError> {
    let mut out = BTreeMap::from([(
        STANDARD_SET,
        MenuSet {
            id: STANDARD_SET,
            standard: true,
            name: STANDARD_SET_NAME.to_string(),
            ..MenuSet::default()
        },
    )]);
    for id in ids(m, MENU_SETS)
        .into_iter()
        .filter(|&id| id > STANDARD_SET)
    {
        let e = entry(MENU_SETS, id)?;
        let text = |k: u8| get_text(m, &join(&e, &[&[k]])).unwrap_or_default();
        let menus = match get(m, join(&e, &[&[TABLE]])) {
            Some(b) => parse_set_menus(b).ok_or(malformed("menu set list"))?,
            None => Vec::new(),
        };
        out.insert(
            id,
            MenuSet {
                id,
                standard: false,
                name: text(NAME),
                comment: text(COMMENT),
                menus,
                uid: get(m, join(&e, &[&[UID]])).cloned(),
                meta: read_meta(m, &e),
            },
        );
    }
    Ok(out)
}

/// Every set, the standard set 1 included, by id.
pub fn read_menu_sets(file: &[u8]) -> Result<BTreeMap<u32, MenuSet>, ScriptError> {
    sets_of(&items(file)?)
}

/// `07` of a set: 2-byte count, then each id as `02 01 <id>`.
pub fn encode_set_menus(menus: &[u32]) -> Option<Vec<u8>> {
    let mut out = u16::try_from(menus.len()).ok()?.to_be_bytes().to_vec();
    for &id in menus {
        out.extend(lp(id)?);
    }
    Some(out)
}

fn parse_set_menus(b: &[u8]) -> Option<Vec<u32>> {
    let (n, mut r) = b.split_first_chunk::<2>()?;
    let mut out = Vec::new();
    for _ in 0..u16::from_be_bytes(*n) {
        let (id, rest) = take_lp(r)?;
        out.push(id);
        r = rest;
    }
    r.is_empty().then_some(out)
}

// -------------------------------------------------------------- writers

/// Adds an entry to `cat` (header `01`, `03`, `04`, `07`; entry `10`,
/// `D8`, metadata). The id is one above the last, at least `first`.
fn add(
    m: &mut Items,
    cat: u8,
    first: u32,
    name: &str,
    who: Author<'_>,
) -> Result<(u32, FullKey), ScriptError> {
    let h = join(&base(cat), &[&[HEADER]]);
    let last = get(m, join(&h, &[&[LAST_ID]]))
        .and_then(|v| Some(u32::from_be_bytes(v.as_slice().try_into().ok()?)));
    let id = last
        .into_iter()
        .chain(ids(m, cat))
        .max()
        .map_or(first, |n| n.saturating_add(1).max(first));
    let idv = id_value(id).ok_or(TableError::NoId)?;
    let id4 = id.to_be_bytes();
    marker(m, &h);
    for k in [NAME_INDEX, ORDER_INDEX, PRESENT] {
        marker(m, &join(&h, &[&[k]]));
    }
    m.insert(
        ItemKey::value(join(&h, &[&[NAME_INDEX], &name_key(name)])),
        idv.clone(),
    );
    m.insert(ItemKey::value(join(&h, &[&[ORDER_INDEX], &id4])), idv);
    m.insert(ItemKey::value(join(&h, &[&[PRESENT], &id4])), Vec::new());
    m.insert(ItemKey::value(join(&h, &[&[LAST_ID]])), id4.to_vec());
    touch(m, &h, who).map_err(TableError::from)?;
    let e = entry(cat, id)?;
    marker(m, &e);
    set_text(m, &join(&e, &[&[NAME]]), name).map_err(TableError::from)?;
    m.insert(
        ItemKey::value(join(&e, &[&[UID]])),
        crate::tables::new_uid(),
    );
    touch(m, &e, who).map_err(TableError::from)?;
    Ok((id, e))
}

/// The names taken in `cat` by custom entries.
fn taken(m: &Items, cat: u8, min: u32) -> Vec<String> {
    ids(m, cat)
        .into_iter()
        .filter(|&id| id >= min)
        .filter_map(|id| get_text(m, &join(&entry(cat, id).ok()?, &[&[NAME]])))
        .collect()
}

/// A new menu for [`create_menu`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewMenu<'a> {
    pub name: &'a str,
    pub comment: &'a str,
    /// *Ignorer le titre*: the title calculation.
    pub title: Option<Calc>,
    /// Key `02` (🔸 [`OPTIONS_OBSERVED`] is the only value seen).
    pub options: [u8; 8],
}

/// Creates an empty custom menu (id ≥ 25); returns its id.
pub fn create_menu(
    file: &mut Vec<u8>,
    menu: &NewMenu<'_>,
    who: Author<'_>,
    storage: Layout,
) -> Result<u32, ScriptError> {
    let before = items(file)?;
    let mut m = before.clone();
    let name = check_name(
        menu.name,
        taken(&m, MENUS, FIRST_MENU).iter().map(String::as_str),
    )
    .map_err(TableError::from)?;
    let (id, e) = add(&mut m, MENUS, FIRST_MENU, &name.name, who)?;
    set_text(&mut m, &join(&e, &[&[COMMENT]]), menu.comment).map_err(TableError::from)?;
    m.insert(
        ItemKey::value(join(&e, &[&[OPTIONS]])),
        menu.options.to_vec(),
    );
    if let Some(t) = &menu.title {
        put_calc(&mut m, &join(&e, &[&[TITLE]]), t);
    }
    commit(file, &before, &m, storage).map_err(TableError::from)?;
    Ok(id)
}

/// The constant `1` (CAL-42a number constant; the source form adds `00 20`).
pub fn calc_one() -> Calc {
    let exec = [
        &[0x10, 0x02, 0x00, 0x01, 0x00, 0x10][..],
        &[0, 0, 0, 1],
        &[0; 8],
    ]
    .concat();
    Calc {
        source: [&exec[..], &[0x00, 0x20]].concat(),
        exec,
    }
}

fn menu_items(file: &[u8], menu: u32) -> Result<(Items, Menu, FullKey), ScriptError> {
    let m = items(file)?;
    let e = entry(MENUS, menu)?;
    if menu < FIRST_MENU || !ids(&m, MENUS).contains(&menu) {
        return Err(TableError::NotFound(menu).into());
    }
    let mn = menu_at(&m, menu, &e)?;
    Ok((m, mn, e))
}

fn write_table(m: &mut Items, e: &[Key], items: &[Item]) -> Result<(), ScriptError> {
    let n = u16::try_from(items.len()).map_err(|_| malformed("item count"))?;
    let mut b = n.to_be_bytes().to_vec();
    items.iter().for_each(|i| b.extend_from_slice(&i.bytes));
    write_cut(m, &join(e, &[&[TABLE]]), &b)?;
    let count = id_value(u32::from(n)).ok_or(TableError::NoId)?;
    marker(m, &join(e, &[&[SUBNODES]]));
    m.insert(ItemKey::value(join(e, &[&[SUBNODES], &[0]])), count);
    Ok(())
}

/// Appends an item to custom menu `menu`, with *Installer si* `install`
/// (`None`: the default `1`); returns its position (0-based).
pub fn add_menu_item(
    file: &mut Vec<u8>,
    menu: u32,
    item: &NewItem,
    install: Option<Calc>,
    who: Author<'_>,
    storage: Layout,
) -> Result<usize, ScriptError> {
    let (before, mn, e) = menu_items(file, menu)?;
    let mut m = before.clone();
    let sub = mn
        .items
        .iter()
        .filter_map(Item::sub_node)
        .max()
        .unwrap_or(0)
        + 1;
    let (sep, command, name) = match item {
        NewItem::Separator => (true, 0, None),
        NewItem::Command { command, name } => (false, *command, name.clone()),
    };
    let bytes = Item::build(sep, command, name.is_some(), sub).ok_or(malformed("item number"))?;
    let s = join(&e, &[&[SUBNODES], &[sub as u8]]);
    marker(&mut m, &s);
    if let Some(n) = &name {
        put_calc(&mut m, &join(&s, &[&[ITEM_NAME]]), n);
    }
    let install = install.unwrap_or_else(calc_one);
    put_calc(&mut m, &join(&s, &[&[INSTALL]]), &install);
    let mut all = mn.items;
    all.push(Item {
        bytes,
        name,
        install: Some(install),
    });
    write_table(&mut m, &e, &all)?;
    touch(&mut m, &e, who).map_err(TableError::from)?;
    commit(file, &before, &m, storage).map_err(TableError::from)?;
    Ok(all.len() - 1)
}

/// Removes the item at `pos` (0-based) of custom menu `menu`, with its
/// sub-node.
pub fn remove_menu_item(
    file: &mut Vec<u8>,
    menu: u32,
    pos: usize,
    who: Author<'_>,
    storage: Layout,
) -> Result<(), ScriptError> {
    let (before, mut mn, e) = menu_items(file, menu)?;
    if pos >= mn.items.len() {
        return Err(malformed("item position"));
    }
    let mut m = before.clone();
    let gone = mn.items.remove(pos);
    if let Some(k) = gone.sub_node().and_then(key_number) {
        remove_under(&mut m, &join(&e, &[&[SUBNODES], &k]));
    }
    write_table(&mut m, &e, &mn.items)?;
    touch(&mut m, &e, who).map_err(TableError::from)?;
    commit(file, &before, &m, storage).map_err(TableError::from)?;
    Ok(())
}

/// Creates set `name` holding `menus` in order (id ≥ 2); returns its id.
pub fn create_menu_set(
    file: &mut Vec<u8>,
    name: &str,
    comment: &str,
    menus: &[u32],
    who: Author<'_>,
    storage: Layout,
) -> Result<u32, ScriptError> {
    let before = items(file)?;
    let mut m = before.clone();
    let name = check_name(name, taken(&m, MENU_SETS, 2).iter().map(String::as_str))
        .map_err(TableError::from)?;
    let list = encode_set_menus(menus).ok_or(malformed("menu set list"))?;
    let (id, e) = add(&mut m, MENU_SETS, STANDARD_SET + 1, &name.name, who)?;
    set_text(&mut m, &join(&e, &[&[COMMENT]]), comment).map_err(TableError::from)?;
    m.insert(ItemKey::value(join(&e, &[&[TABLE]])), list);
    commit(file, &before, &m, storage).map_err(TableError::from)?;
    Ok(id)
}

/// SCH-08 v1.1 §2.4: key `18` of the set catalogue header `40/01`, the
/// file's default set (*Menus par défaut du fichier*) as `01` + its id.
pub const DEFAULT_SET: u8 = 0x18;

fn default_set_key() -> FullKey {
    join(&base(MENU_SETS), &[&[HEADER], &[DEFAULT_SET]])
}

/// The file's default set; the standard set when the key is absent or
/// unreadable (a new file has `01 01`).
pub fn read_default_set(file: &[u8]) -> Result<u32, ScriptError> {
    Ok(get(&items(file)?, default_set_key())
        .and_then(|v| crate::tables::parse_id_value(v))
        .unwrap_or(STANDARD_SET))
}

/// Sets the file's default set (the bottom pop-up of *Gérer les menus
/// personnalisés*, M10): only key `40/01/18` changes.
pub fn write_default_set(file: &mut Vec<u8>, set: u32, storage: Layout) -> Result<(), ScriptError> {
    let before = items(file)?;
    let mut m = before.clone();
    let v = id_value(set).ok_or(TableError::NoId)?;
    marker(&mut m, &join(&base(MENU_SETS), &[&[HEADER]]));
    m.insert(ItemKey::value(default_set_key()), v);
    commit(file, &before, &m, storage).map_err(TableError::from)?;
    Ok(())
}

/// The set a layout uses: its field 3, or for 0 (*[Menus par défaut du
/// fichier]*) the file's `default` (§2.4).
pub fn layout_set(field3: u32, default: u32) -> u32 {
    if field3 == 0 { default } else { field3 }
}

// ------------------------------------------------------------ semantics

/// `Get ( CustomMenuSetName )` for set `set` (CAL-32): empty for the
/// standard set, else the set's name (empty when unknown). 0 is the
/// file's default set (SCH-08 v1.1 §2.4).
pub fn custom_menu_set_name(file: &[u8], set: u32) -> Result<String, ScriptError> {
    let set = layout_set(set, read_default_set(file)?);
    if set <= STANDARD_SET {
        return Ok(String::new());
    }
    Ok(read_menu_sets(file)?
        .remove(&set)
        .map(|s| s.name)
        .unwrap_or_default())
}

/// One item of the modelled bar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BarItem {
    /// The shown name (`&` access marks removed); empty for a separator.
    pub name: String,
    pub separator: bool,
    pub shortcut: Option<&'static str>,
}

/// One menu of the modelled bar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BarMenu {
    /// The menu id; 0 for the added *Outils*.
    pub id: u32,
    pub title: String,
    /// Custom menus only; a standard menu's items are not modelled.
    pub items: Vec<BarItem>,
}

/// The value of a constant calculation (CAL-42a: a text constant, or a
/// whole number of one limb); `None` otherwise. Usable as [`menu_bar`]'s
/// evaluator when no engine is at hand.
pub fn constant_value(c: &Calc) -> Option<String> {
    match c.exec.as_slice() {
        [0x13, _, t @ .., 0] => decode_text(t).ok(),
        [0x10, 0x02, 0x00, 0x01, 0x00, 0x10, a, b, c, d, rest @ ..]
            if rest.len() == 8 && rest.iter().all(|&x| x == 0) =>
        {
            Some(u32::from_be_bytes([*a, *b, *c, *d]).to_string())
        }
        _ => None,
    }
}

/// The menu bar of set `set` (§2.2, §4) in browse mode: its menus in
/// order, each *Installer si* evaluated by `eval` (installed when the
/// result is a non-zero number; no calculation installs), then *Outils*
/// (with `full_access`) and *Quitter*. The standard set gives an empty
/// list (not modelled).
pub fn menu_bar(
    menus: &BTreeMap<u32, Menu>,
    set: &MenuSet,
    full_access: bool,
    eval: &dyn Fn(&Calc) -> Option<String>,
) -> Vec<BarMenu> {
    if set.standard {
        return Vec::new();
    }
    let strip = |s: &str| s.replace('&', "");
    let installed = |c: &Option<Calc>| {
        c.as_ref().is_none_or(|c| {
            eval(c)
                .and_then(|v| v.trim().replace(',', ".").parse::<f64>().ok())
                .is_some_and(|n| n != 0.0)
        })
    };
    let mut bar: Vec<BarMenu> = set
        .menus
        .iter()
        .filter_map(|id| menus.get(id))
        .map(|mn| BarMenu {
            id: mn.id,
            title: mn
                .title
                .as_ref()
                .and_then(eval)
                .unwrap_or_else(|| mn.name.clone()),
            items: mn
                .items
                .iter()
                .filter(|i| installed(&i.install))
                .map(|i| {
                    let info = command_info(i.command());
                    let name = match (&i.name, info) {
                        _ if i.separator() => String::new(),
                        (Some(c), _) => eval(c).unwrap_or_default(),
                        (None, Some((n, _))) => n.to_string(),
                        (None, None) => "<inconnu>".to_string(),
                    };
                    BarItem {
                        name: strip(&name),
                        separator: i.separator(),
                        shortcut: info.map(|(_, s)| s).filter(|_| !i.separator()),
                    }
                })
                .collect(),
        })
        .collect();
    if full_access {
        let at = bar.iter().position(|b| b.id == 3).unwrap_or(bar.len());
        let tools = BarMenu {
            id: 0,
            title: "Outils".to_string(),
            items: Vec::new(),
        };
        bar.insert(at, tools);
    }
    if !bar.iter().any(|b| b.title == "Fichier")
        && let Some(first) = bar.first_mut()
    {
        first.items.push(BarItem {
            name: "Quitter".to_string(),
            separator: false,
            shortcut: Some("Ctrl+Q"),
        });
    }
    bar
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn item_bytes() {
        let b = Item::build(false, COPY, false, 3).unwrap_or([0; ITEM_LEN]);
        let it = Item {
            bytes: b,
            name: None,
            install: None,
        };
        assert_eq!(&b[19..25], &[0x40, 2, 1, 3, 2, 1]);
        assert_eq!(
            (it.command(), it.sub_node(), it.overridden()),
            (COPY, Some(3), false)
        );
        assert!(Item::build(true, 0, false, 128).is_none());
    }
}
