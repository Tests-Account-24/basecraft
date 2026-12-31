//! SCH-08 v1.1: custom menus (catalogue `41`) and menu sets (catalogue
//! `40`), the menu bar they give, and `Get ( CustomMenuSetName )`.
//!
//! - [`read_menus`] / [`create_menu`] / [`add_menu_item`] /
//!   [`update_menu_item`] / [`remove_menu_item`]: `41/05/<id>` (`10` name, `03` comment, `01`
//!   title calculation, `02` options, `05/<n>` item sub-nodes, `07` the
//!   37-byte item table). Ids 1–24 are the [`STANDARD_MENUS`].
//! - [`read_menu_sets`] / [`create_menu_set`] / [`update_menu_set`]: `40/05/<id>` (`10`, `03`,
//!   `07` the ordered menus). Id 1 is the standard set.
//! - [`name_key`]: the name index key of both catalogues.
//! - [`menu_bar`]: the modelled bar of a set (§2.2), [`custom_menu_set_name`].
//! - The layout's set (field 3) is [`crate::layouts::LayoutEntry::menu_set`]
//!   and [`crate::layouts::set_layout_menu_set`]; 0 is the file's default
//!   set ([`read_default_set`] / [`write_default_set`], key `40/01/18`,
//!   v1.1 §2.4), resolved by [`layout_set`].
//! - v1.6: [`duplicate_menu_set`], [`delete_menu_set`] (§2.9), the menu's
//!   own *Installer si* `41/05/<id>/25` ([`set_menu_install`]), the item's
//!   shortcut, action flag and sub-menu link ([`set_item_overrides`],
//!   [`NewItem::Submenu`], §2.10).
//! - v1.8 §2.13: the action's step ([`Item::step_record`],
//!   [`Item::params`], [`set_item_action`]), moves ([`order_menu_items`]).
//!
//! Choices, each 🔸 or silent in the spec:
//! - header: `01` name index, `03` keyed by the id (4 bytes), `04` = the
//!   last id (4 bytes, as the spec says; it equalled the count in every
//!   sample), `07/<id 4 bytes>` empty; `00` the last id given (§2.9), for
//!   the menus only in a file that has it (their `00` was not observed);
//!   the standard entries 1–24 and set 1 are not written to a file that
//!   lacks them;
//! - name index key: `0301`, the REC-03c *Français* weights of the name,
//!   `0302`, then `00 00 00` as SCH-01's keys (the spec's `0000…`);
//! - a calculation node is `04` = `01 00`, `05`, `06` (as SCR-01);
//! - every item gets a sub-node with `25` (*Installer si*, given or `1`),
//!   a separator too; `05/00` is the highest sub-node number (v1.8);
//!   numbers above 127 are refused (the 37-byte link has room for a 1-byte key);
//! - an entry gets a new `D8` and its `FC` metadata, as other catalogues;
//! - menu names are checked as table names (SCH-01 §2.3) among the
//!   custom menus, set names among the custom sets;
//! - the bar: *Outils* goes before the first *Fenêtre* (its place in the
//!   standard bar), else last, and only with `full_access`; *Quitter*
//!   (Ctrl+Q) ends the first menu unless a menu is titled *Fichier*;
//! - a menu's *Installer si* `1` is not stored (removed when set back);
//! - the shortcut's modifier bits of byte 11 are §2.10's expected ones
//!   (Ctrl `01`, Alt `02`, Maj `04`; only Ctrl+Maj = `05` was seen), and
//!   byte 9 is read as a virtual-key code (`4B` = `K`): letters and
//!   digits only;
//! - a sub-menu's id from 128 on takes SCR-01 §2.3.1's longer form;
//! - v1.8 §2.13: *Exécuter script*'s script from 128 on too; a step that
//!   names a field, a layout or another object is neither written nor
//!   given to run (its place in the item is not known), its bytes kept;
//! - deleting a set removes its `01`, `03`, `07` header entries and keeps
//!   `00` and `04` (the last id), so the id is not reused.

use std::collections::BTreeMap;

use crate::english::shown;
use crate::occurrences::{lp, take_lp};
use crate::scripts::{
    Calc, ObjRef, PERFORM_SCRIPT, STEP_LEN, ScriptError, decode_ref, encode_ref, read_cut,
    write_cut,
};
use crate::stream::{FullKey, Key};
use crate::tables::{
    Author, ENTRIES, HEADER, Items, Meta, NAME, NAME_INDEX, ORDER_INDEX, TableError, check_name,
    collation_key, commit, get, get_text, id_value, items, join, key_number, marker,
    parse_id_value, parse_key_number, read_meta, remove_under, set_text, touch, under,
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
    "Activer le Modèle",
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
/// *Copier* (*Edition*): 57634.
pub const COPY: u32 = 0x0000_E122;

/// v1.5 §2.8: the standard command ids (bytes 4–7 of an item), as the
/// standard menu bar shows them (Browse mode, and *Edition*'s Layout-mode
/// items).
pub mod cmd {
    pub const UNDO: u32 = 49320;
    pub const REDO: u32 = 49321;
    pub const CUT: u32 = 57635;
    pub const COPY: u32 = super::COPY;
    pub const PASTE: u32 = 57637;
    pub const CLEAR: u32 = 57632;
    pub const SELECT_ALL: u32 = 57642;
    pub const EXPORT_FIELD: u32 = 50217;
    pub const PREFERENCES: u32 = 49153;
    pub const BROWSE_MODE: u32 = 49155;
    pub const FIND_MODE: u32 = 49158;
    pub const LAYOUT_MODE: u32 = 49156;
    pub const PREVIEW_MODE: u32 = 49157;
    pub const VIEW_FORM: u32 = 50197;
    pub const VIEW_LIST: u32 = 50198;
    pub const VIEW_TABLE: u32 = 50199;
    pub const TOOLBAR: u32 = 49173;
    pub const CUSTOMIZE_TOOLBAR: u32 = 49322;
    pub const FORMATTING_BAR: u32 = 50204;
    pub const RULER: u32 = 50200;
    pub const ACTUAL_SIZE: u32 = 55821;
    pub const ZOOM_IN: u32 = 49254;
    pub const ZOOM_OUT: u32 = 49255;
    pub const FIND_REPLACE: u32 = 49273;
    pub const FIND_AGAIN: u32 = 49274;
    pub const REPLACE_FIND_AGAIN: u32 = 49276;
    pub const FIND_SELECTED: u32 = 49278;
    pub const CHECK_SELECTION: u32 = 49163;
    pub const CHECK_RECORD: u32 = 49164;
    pub const CHECK_ALL: u32 = 49165;
    pub const CORRECT_WORD: u32 = 49162;
    pub const DICTIONARIES: u32 = 49167;
    pub const USER_DICTIONARY: u32 = 49166;
    pub const COPY_STYLE: u32 = 51407;
    pub const PASTE_STYLE: u32 = 51408;
    pub const REVERT_STYLE: u32 = 51409;
    pub const DUPLICATE: u32 = 49182;
}

/// v1.5 §2.8: each known command's default item name (`&` before the
/// access key where known) and shortcut.
pub const STANDARD_COMMANDS: [(u32, &str, &str); 37] = [
    (cmd::UNDO, "Annuler", "Ctrl+Z"),
    (cmd::REDO, "Rétablir", "Ctrl+Y"),
    (cmd::CUT, "Couper", "Ctrl+X"),
    (cmd::COPY, "Copi&er", "Ctrl+C"),
    (cmd::PASTE, "Coller", "Ctrl+V"),
    (cmd::CLEAR, "Effacer", "Suppr"),
    (cmd::SELECT_ALL, "Tout sélectionner", "Ctrl+A"),
    (cmd::EXPORT_FIELD, "Exporter le contenu de la rubrique…", ""),
    (cmd::PREFERENCES, "Réglages…", ""),
    (cmd::BROWSE_MODE, "Mode Utilisation", "Ctrl+B"),
    (cmd::FIND_MODE, "Mode Recherche", "Ctrl+F"),
    (cmd::LAYOUT_MODE, "Mode Modèle", "Ctrl+L"),
    (cmd::PREVIEW_MODE, "Mode Prévisualisation", "Ctrl+U"),
    (cmd::VIEW_FORM, "Afficher sous forme de formulaire", ""),
    (cmd::VIEW_LIST, "Afficher sous forme de liste", ""),
    (cmd::VIEW_TABLE, "Afficher sous forme de tableau", ""),
    (cmd::TOOLBAR, "Barre d'outils", "Ctrl+Alt+S"),
    (
        cmd::CUSTOMIZE_TOOLBAR,
        "Personnaliser la barre d'outils…",
        "",
    ),
    (cmd::FORMATTING_BAR, "Barre de texte", ""),
    (cmd::RULER, "Règle", ""),
    (cmd::ACTUAL_SIZE, "Taille réelle", ""),
    (cmd::ZOOM_IN, "Agrandir", "F3"),
    (cmd::ZOOM_OUT, "Réduire", "Maj+F3"),
    (cmd::FIND_REPLACE, "Rechercher et remplacer…", ""),
    (cmd::FIND_AGAIN, "Rechercher de nouveau", ""),
    (
        cmd::REPLACE_FIND_AGAIN,
        "Remplacer et poursuivre la recherche",
        "",
    ),
    (cmd::FIND_SELECTED, "Rechercher sélection", ""),
    (cmd::CHECK_SELECTION, "Vérifier la sélection…", ""),
    (cmd::CHECK_RECORD, "Vérifier l'enregistrement…", ""),
    (cmd::CHECK_ALL, "Tout vérifier…", ""),
    (cmd::CORRECT_WORD, "Orthographes proposées…", ""),
    (cmd::DICTIONARIES, "Sélectionner des dictionnaires…", ""),
    (cmd::USER_DICTIONARY, "Dictionnaire utilisateur…", ""),
    (cmd::COPY_STYLE, "Copier le style de l'objet", ""),
    (cmd::PASTE_STYLE, "Coller le style de l'objet", ""),
    (cmd::REVERT_STYLE, "Restaurer modif. dans Style", ""),
    (cmd::DUPLICATE, "Dupliquer", ""),
];
/// 🔸 Key `02` of the test menu (*Prévisualisation* unchecked).
pub const OPTIONS_OBSERVED: [u8; 8] = [0, 0, 0, 0, 0, 0, 0, 0x1F];
/// Bytes per item of the table `07`.
pub const ITEM_LEN: usize = 37;

/// v1.4 §2.6: the bits of key `02`'s low 4 bytes.
pub mod opt {
    /// The title is overridden (*Ignorer le titre*).
    pub const TITLE: u32 = 0x01;
    /// 🔸 Set for a menu started empty, clear for one started from a
    /// standard menu: copied as observed, not interpreted.
    pub const STARTED_EMPTY: u32 = 0x06;
    /// *Inclure dans le mode* › *Utilisation*.
    pub const BROWSE: u32 = 0x08;
    /// › *Recherche*.
    pub const FIND: u32 = 0x10;
    /// › *Prévisualisation*.
    pub const PREVIEW: u32 = 0x20;
    pub const MODES: u32 = BROWSE | FIND | PREVIEW;
}

/// Key `02`: the standard menu it was started from (§2.5, 0 = empty) in
/// the high 4 bytes, the [`opt`] bits in the low 4.
pub fn encode_options(base: u32, bits: u32) -> [u8; 8] {
    let mut b = [0; 8];
    b[..4].copy_from_slice(&base.to_be_bytes());
    b[4..].copy_from_slice(&bits.to_be_bytes());
    b
}

/// What a standard menu's item is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StdKind {
    Command,
    Separator,
    Submenu,
}

/// One item of a standard menu: its name (`&` before the access key
/// where known), shortcut, kind and command id (v1.5 §2.8; 0 for a
/// separator, the standard menu's id for a sub-menu, §2.3).
pub type StdItem = (&'static str, &'static str, StdKind, u32);

/// A standard menu a custom menu can start from (v1.4 §2.5): its number
/// in key `02`, its name, the title *Ignorer le titre* offers, its items.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StandardBase {
    pub number: u32,
    pub name: &'static str,
    pub title: &'static str,
    pub items: &'static [StdItem],
}

use StdKind::{Command as C, Separator as S, Submenu as U};

/// The standard menus whose number is known (§2.5: *Edition* 3,
/// *Affichage* 4; 🔸 the others). *Edition*'s items are §2.5's then, as
/// APP-01's annex, *Exporter le contenu de la rubrique…* and *Réglages…*
/// (16 in all, as observed). *Affichage*'s are APP-01's annex (Browse
/// mode): 20, as CM12. Command ids: v1.5 §2.8.
pub const STANDARD_BASES: [StandardBase; 2] = [
    StandardBase {
        number: 3,
        name: "Edition",
        title: "\"&Edition\"",
        items: &[
            ("Annuler", "Ctrl+Z", C, cmd::UNDO),
            ("Rétablir", "Ctrl+Y", C, cmd::REDO),
            ("", "", S, 0),
            ("Couper", "Ctrl+X", C, cmd::CUT),
            ("Copi&er", "Ctrl+C", C, cmd::COPY),
            ("Coller", "Ctrl+V", C, cmd::PASTE),
            ("Effacer", "", C, cmd::CLEAR),
            ("", "", S, 0),
            ("Tout sélectionner", "Ctrl+A", C, cmd::SELECT_ALL),
            ("", "", S, 0),
            ("Rechercher et remplacer", "", U, 10),
            ("Orthographe", "", U, 18),
            ("", "", S, 0),
            (
                "Exporter le contenu de la rubrique…",
                "",
                C,
                cmd::EXPORT_FIELD,
            ),
            ("", "", S, 0),
            ("Réglages…", "", C, cmd::PREFERENCES),
        ],
    },
    StandardBase {
        number: 4,
        name: "Affichage",
        // As *Edition*'s: `&` before the first letter.
        title: "\"&Affichage\"",
        items: &[
            ("Mode Utilisation", "Ctrl+B", C, cmd::BROWSE_MODE),
            ("Mode Recherche", "Ctrl+F", C, cmd::FIND_MODE),
            ("Mode Modèle", "Ctrl+L", C, cmd::LAYOUT_MODE),
            ("Mode Prévisualisation", "Ctrl+U", C, cmd::PREVIEW_MODE),
            ("", "", S, 0),
            ("Activer le modèle", "", U, 7),
            ("", "", S, 0),
            ("Afficher sous forme de formulaire", "", C, cmd::VIEW_FORM),
            ("Afficher sous forme de liste", "", C, cmd::VIEW_LIST),
            ("Afficher sous forme de tableau", "", C, cmd::VIEW_TABLE),
            ("", "", S, 0),
            ("Barre d'outils", "Ctrl+Alt+S", C, cmd::TOOLBAR),
            (
                "Personnaliser la barre d'outils…",
                "",
                C,
                cmd::CUSTOMIZE_TOOLBAR,
            ),
            ("Barre de texte", "", C, cmd::FORMATTING_BAR),
            ("", "", S, 0),
            ("Règle", "", C, cmd::RULER),
            ("", "", S, 0),
            ("Taille réelle", "", C, cmd::ACTUAL_SIZE),
            ("Agrandir", "F3", C, cmd::ZOOM_IN),
            ("Réduire", "Maj+F3", C, cmd::ZOOM_OUT),
        ],
    },
];

/// The standard menus *Créer…* lists (§2.1, §2.5), in its order; only
/// those of [`STANDARD_BASES`] can be started from here.
pub const CREATE_LIST: [&str; 7] = [
    "Affichage",
    "Aide",
    "Edition",
    "Enregistrements",
    "Fichier",
    "FileMaker Pro",
    "Insertion",
];

/// The standard menu numbered `number` in key `02`.
pub fn standard_base(number: u32) -> Option<&'static StandardBase> {
    STANDARD_BASES.iter().find(|b| b.number == number)
}

/// Byte 3 of an item taken from a standard menu (§2.5).
pub const FROM_STANDARD: u8 = 0x70;
/// Byte 3 of a sub-menu taken from a standard menu (v1.5 §2.8).
pub const SUBMENU_FROM_STANDARD: u8 = 0x30;

/// Byte 3 of the standard item `s` in a copy (v1.5 §2.8): `30` for a
/// sub-menu, `40` for *Réglages…*, else [`FROM_STANDARD`] (🔸 a
/// separator's byte 3 was not given; kept at `70`).
pub fn standard_byte3(s: &StdItem) -> u8 {
    match s {
        (_, _, StdKind::Submenu, _) => SUBMENU_FROM_STANDARD,
        (_, _, _, cmd::PREFERENCES) => 0x40,
        _ => FROM_STANDARD,
    }
}

const TITLE: u8 = 0x01;
const OPTIONS: u8 = 0x02;
const COMMENT: u8 = 0x03;
const LAST_ID: u8 = 0x04;
const LAST_GIVEN: u8 = 0x00;
const SUBNODES: u8 = 0x05;
const TABLE: u8 = 0x07;
const PRESENT: u8 = 0x07;
const ITEM_NAME: u8 = 0x10;
const INSTALL: u8 = 0x25;
const UID: u8 = 0xD8;
const FC: u8 = 0xFC;

/// A standard command's default item name (`&` before the access key)
/// and shortcut ([`STANDARD_COMMANDS`]).
pub fn command_info(command: u32) -> Option<(&'static str, &'static str)> {
    STANDARD_COMMANDS
        .iter()
        .find(|c| c.0 == command)
        .map(|&(_, n, k)| (n, k))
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
    /// v1.8 §2.13: the rest of the sub-node `05/<n>`, keys relative to
    /// it: the options of the action's step, as under a script's step
    /// number (SCR-01 §2.5). The item's own `D8` and `FC…` are left out.
    pub params: Vec<crate::tree::Item>,
}

/// Bytes 12–19 of an item with no action chosen (v1.8 §2.13): *Exécuter
/// script*, no parameter, flags `0040`.
const DEFAULT_STEP: [u8; 8] = [0, 1, 0, 0, 0, 0, 0, 0x40];

/// Whether `k`, a key right under an item's sub-node, is a step's: a part
/// (`0000`…), or what a script keeps under a step number (stored sort,
/// requests, data source, [`crate::scripts::RAW_KEYS`]).
fn step_key(k: &[u8]) -> bool {
    match *k {
        [a, _] => a & 0x7F == 0,
        [k] => matches!(k, 0x06 | 0x0A | 0x20) || crate::scripts::RAW_KEYS.contains(&k),
        _ => false,
    }
}

impl Item {
    /// A new item's bytes (§2.3): `sub` is its sub-node number.
    fn build(separator: bool, command: u32, overridden: bool, sub: u32) -> Option<[u8; ITEM_LEN]> {
        let mut b = [0u8; ITEM_LEN];
        b[0] = if separator { 0x80 } else { 0 };
        b[3] = 0x40 | u8::from(overridden);
        b[4..8].copy_from_slice(&command.to_be_bytes());
        b[12..20].copy_from_slice(&DEFAULT_STEP);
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
    /// The sub-node of bytes 20–22.
    pub fn sub_node(&self) -> Option<u32> {
        take_lp(&self.bytes[20..23]).map(|(n, _)| n)
    }
    /// v1.6 §2.10: byte 0 `40`: a sub-menu, the reference at bytes 23–25
    /// (v1.8 §2.13) its menu id; byte 25 alone, as BaseCraft 0.1.2 wrote
    /// the ids from 128 on.
    pub fn submenu(&self) -> Option<u32> {
        let id = take_lp(&self.bytes[23..]).map_or(u32::from(self.bytes[25]), |(id, _)| id);
        (self.bytes[0] & 0xC0 == 0x40).then_some(id)
    }
    /// v1.6 §2.10: flag `02` of byte 3: the shortcut is overridden, byte 9
    /// the key, byte 11 the modifiers ([`shortcut_text`]).
    pub fn shortcut(&self) -> Option<(u8, u8)> {
        (self.bytes[3] & flag::SHORTCUT != 0).then_some((self.bytes[9], self.bytes[11]))
    }
    /// v1.6 §2.10: flag `08` of byte 3: the action is overridden, by the
    /// step of [`Self::step_record`].
    pub fn action(&self) -> bool {
        self.bytes[3] & flag::ACTION != 0
    }
    /// v1.8 §2.13: the action's step as a script's 28-byte record (SCR-01
    /// §2.3) without its number; its options are [`Self::params`].
    /// `None` when a part of it is not understood: a reference other than
    /// *Exécuter script*'s (🔸 its place in the item), or an unknown key
    /// in the sub-node.
    pub fn step_record(&self) -> Option<[u8; STEP_LEN]> {
        self.sub_node()?;
        if !self
            .params
            .iter()
            .all(|(k, _)| k.full.first().is_some_and(|k| step_key(k)))
        {
            return None;
        }
        let mut r = [0; STEP_LEN];
        r[20..].copy_from_slice(&self.bytes[12..20]);
        let reference = &self.bytes[23..];
        if reference.iter().any(|&b| b != 0) {
            if step_code(&r) != PERFORM_SCRIPT {
                return None;
            }
            let (id, _) = take_lp(reference)?;
            if id != 0 {
                r[6..16].copy_from_slice(&encode_ref(Some(ObjRef::Object(id)), 0).ok()?);
            }
        }
        Some(r)
    }
    /// Taken from a standard menu (byte 3 = [`FROM_STANDARD`], or `30`
    /// for a sub-menu, v1.5 §2.8).
    pub fn from_standard(&self) -> bool {
        self.bytes[3] & SUBMENU_FROM_STANDARD == SUBMENU_FROM_STANDARD
    }
}

/// The step code of a record, a disabled step's too (SCR-01 §2.3).
fn step_code(r: &[u8; STEP_LEN]) -> u16 {
    i16::from_be_bytes([r[20], r[21]]).unsigned_abs()
}

/// Bytes 23–36 of an item for the step record `r` (v1.8 §2.13): the
/// script of *Exécuter script* (`02 01 00` = none), zeros for a step that
/// names nothing. `None` for any other reference or fixed repetition: its
/// place in the item is 🔸.
fn step_reference(r: &[u8; STEP_LEN]) -> Option<[u8; ITEM_LEN - 23]> {
    let mut out = [0; ITEM_LEN - 23];
    let named = r[6..20].iter().any(|&b| b != 0);
    if step_code(r) == PERFORM_SCRIPT {
        let id = match decode_ref(r[6..16].try_into().ok()?).ok()?.0 {
            None => 0,
            Some(ObjRef::Object(id)) => id,
            Some(_) => return None,
        };
        let l = lp(id)?;
        out.get_mut(..l.len())?.copy_from_slice(&l);
    } else if named {
        return None;
    }
    Some(out)
}

/// Whether [`set_item_action`] can write the step record `r`.
pub fn step_fits(r: &[u8; STEP_LEN]) -> bool {
    step_reference(r).is_some()
}

impl Menu {
    /// Key `02`'s high 4 bytes: the standard menu it was started from
    /// (§2.5), 0 for an empty menu.
    pub fn base(&self) -> u32 {
        self.options
            .as_deref()
            .and_then(|o| o.get(..4)?.try_into().ok())
            .map_or(0, u32::from_be_bytes)
    }
    /// Key `02`'s low 4 bytes ([`opt`]); every mode when it is absent.
    pub fn bits(&self) -> u32 {
        self.options
            .as_deref()
            .and_then(|o| o.get(4..8)?.try_into().ok())
            .map_or(opt::MODES, u32::from_be_bytes)
    }
    /// Shown in the mode of `bit` ([`opt::BROWSE`], …).
    pub fn in_mode(&self, bit: u32) -> bool {
        self.bits() & bit != 0
    }
    /// The menu id of the sub-menu item `it` (0 = none chosen): its own
    /// ([`Item::submenu`]). A sub-menu copied from a standard menu without
    /// it is the one of its place there: BaseCraft up to 0.1.5 wrote it as
    /// a command with nothing set but its byte 3. `None` for another item.
    pub fn submenu_of(&self, it: &Item) -> Option<u32> {
        let own = it.submenu();
        let old = it.bytes[0] == 0 && it.bytes[3] == SUBMENU_FROM_STANDARD && it.command() == 0;
        if !(old || own == Some(0) && it.from_standard()) {
            return own;
        }
        let copied = || {
            let n = usize::try_from(it.sub_node()?).ok()?.checked_sub(1)?;
            let s = standard_base(self.base())?.items.get(n)?;
            (s.2 == StdKind::Submenu).then_some(s.3)
        };
        copied().or(own)
    }
}

/// v1.6 §2.10: the flags of byte 3 (over `40`).
pub mod flag {
    pub const NAME: u8 = 0x01;
    pub const SHORTCUT: u8 = 0x02;
    pub const ACTION: u8 = 0x08;
}

/// The modifiers of byte 11: Ctrl is 4 (IO-07 §2.5.5: `modifier="4"` for
/// Ctrl+C), so Shift is 1 (v1.6 §2.10: Ctrl+Maj = `05`); 🔸 Alt, the bit
/// left between them.
pub mod modifier {
    pub const CTRL: u8 = 0x04;
    pub const ALT: u8 = 0x02;
    pub const SHIFT: u8 = 0x01;
}

/// The shortcut of bytes 9 and 11 as the dialogs show it, « Ctrl+Maj+K »;
/// `None` for a key other than a letter or a digit (🔸).
pub fn shortcut_text(key: u8, mods: u8) -> Option<String> {
    if !key.is_ascii_uppercase() && !key.is_ascii_digit() {
        return None;
    }
    let mut s = String::new();
    for (bit, name) in [
        (modifier::CTRL, "Ctrl+"),
        (modifier::ALT, "Alt+"),
        (modifier::SHIFT, "Maj+"),
    ] {
        if mods & bit != 0 {
            s.push_str(name);
        }
    }
    s.push(char::from(key));
    Some(s)
}

/// A new item for [`add_menu_item`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NewItem {
    Separator,
    /// v1.6 §2.10: a sub-menu showing menu `id` (byte 0 `40`, byte 25);
    /// 🔸 0 when none was chosen.
    Submenu(u32),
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
    /// v1.6 §2.10: `25`, the menu's own *Installer si*.
    pub install: Option<Calc>,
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
                params: Vec::new(),
            };
            if let Some(k) = it.sub_node().and_then(key_number) {
                let s = join(e, &[&[SUBNODES], &k]);
                it.name = calc_at(m, &join(&s, &[&[ITEM_NAME]]));
                it.install = calc_at(m, &join(&s, &[&[INSTALL]]));
                it.params = under(m, &s)
                    .filter(|(k, _)| {
                        k.full.get(s.len()).is_some_and(|k| {
                            !matches!(k[..], [ITEM_NAME | INSTALL | UID] | [FC, ..])
                        })
                    })
                    .map(|(k, v)| {
                        let full = k.full[s.len()..].to_vec();
                        (ItemKey { full, kind: k.kind }, v.clone())
                    })
                    .collect();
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
        install: calc_at(m, &join(e, &[&[INSTALL]])),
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
    menus_of(&crate::tables::items_under(file, &base(MENUS))?)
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
    sets_of(&crate::tables::items_under(file, &base(MENU_SETS))?)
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

/// Adds an entry to `cat` (header `00`, `01`, `03`, `04`, `07`; entry
/// `10`, `D8`, metadata). The id is one above the last, at least `first`.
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
    // §2.9: `00` moves on too (SCH-01 §2.2: the last id assigned).
    let given_at = join(&h, &[&[LAST_GIVEN]]);
    let given = get(m, given_at.clone()).cloned();
    let id = last
        .into_iter()
        .chain(given.as_deref().and_then(parse_id_value))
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
    if cat == MENU_SETS || given.is_some() {
        m.insert(ItemKey::value(given_at), idv.clone());
    }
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

/// « <name> Copie », then 🔸 « <name> Copie 2 »… as the new empty menus
/// (§2.12) when it is taken.
fn copy_name(name: &str, taken: &[String]) -> String {
    let copy = format!("{name} {}", shown("Copie"));
    let free = |n: &String| {
        check_name(n, taken.iter().map(String::as_str)) != Err(crate::tables::NameError::Taken)
    };
    std::iter::once(copy.clone())
        .chain((2..=taken.len() + 1).map(|i| format!("{copy} {i}")))
        .find(free)
        .unwrap_or(copy)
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
    // v1.8 §2.13: the highest sub-node number, not the count.
    let last = items.iter().filter_map(Item::sub_node);
    let last = last.fold(last_sub_node(m, e), u32::max);
    let last = id_value(last).ok_or(TableError::NoId)?;
    marker(m, &join(e, &[&[SUBNODES]]));
    m.insert(ItemKey::value(join(e, &[&[SUBNODES], &[0]])), last);
    Ok(())
}

/// `05` key `00` of the menu at `e`: the highest sub-node number.
fn last_sub_node(m: &Items, e: &[Key]) -> u32 {
    get(m, join(e, &[&[SUBNODES], &[0]]))
        .and_then(|v| parse_id_value(v))
        .unwrap_or(0)
}

/// Removes the options of the action's step from the item sub-node `s`.
fn clear_step(m: &mut Items, s: &[Key]) {
    let gone: Vec<ItemKey> = under(m, s)
        .filter(|(k, _)| k.full.get(s.len()).is_some_and(|k| step_key(k)))
        .map(|(k, _)| k.clone())
        .collect();
    for k in &gone {
        m.remove(k);
    }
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
    // A number never used; past 127 (🔸 a longer link) one free again.
    let linked: Vec<u32> = mn.items.iter().filter_map(Item::sub_node).collect();
    let last = linked.iter().copied().fold(last_sub_node(&m, &e), u32::max);
    let free = |n: &u32| {
        let s = join(&e, &[&[SUBNODES], &[*n as u8]]);
        !linked.contains(n) && under(&m, &s).next().is_none()
    };
    let sub = (last.saturating_add(1)..128)
        .chain(1..128)
        .find(free)
        .ok_or(malformed("item number"))?;
    let (sep, command, name) = match item {
        NewItem::Separator => (true, 0, None),
        NewItem::Submenu(_) => (false, 0, None),
        NewItem::Command { command, name } => (false, *command, name.clone()),
    };
    let mut bytes =
        Item::build(sep, command, name.is_some(), sub).ok_or(malformed("item number"))?;
    set_submenu(&mut bytes, item)?;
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
        params: Vec::new(),
    });
    write_table(&mut m, &e, &all)?;
    touch(&mut m, &e, who).map_err(TableError::from)?;
    commit(file, &before, &m, storage).map_err(TableError::from)?;
    Ok(all.len() - 1)
}

/// v1.4 §2.5: a menu started from the standard menu `number`
/// ([`STANDARD_BASES`]): « <name> Copie », the default title, every mode
/// (key `02` = `number` + [`opt::MODES`]), and the standard items, byte 3
/// [`standard_byte3`], the command id (v1.5 §2.8) or the sub-menu's menu
/// (byte 0 `40`, §2.10), sub-node `n` for the `n`-th. Each gets
/// *Installer si* `1` (🔸 the calculation FileMaker stores for the first
/// three is not decoded). Returns its id.
pub fn create_menu_from_standard(
    file: &mut Vec<u8>,
    number: u32,
    who: Author<'_>,
    storage: Layout,
) -> Result<u32, ScriptError> {
    let base = standard_base(number).ok_or(malformed("standard menu"))?;
    let m = crate::tables::items_under(file, &self::base(MENUS))?;
    let name = copy_name(&shown(base.name), &taken(&m, MENUS, FIRST_MENU));
    let new = NewMenu {
        name: &name,
        comment: "",
        title: None,
        options: encode_options(number, opt::MODES),
    };
    let id = create_menu(file, &new, who, storage)?;
    let (before, _, e) = menu_items(file, id)?;
    let mut m = before.clone();
    let mut all = Vec::new();
    for (n, si) in (1u8..).zip(base.items) {
        let submenu = si.2 == StdKind::Submenu;
        let command = if submenu { 0 } else { si.3 };
        let mut bytes = Item::build(si.2 == StdKind::Separator, command, false, u32::from(n))
            .ok_or(malformed("item number"))?;
        bytes[3] = standard_byte3(si);
        if submenu {
            set_submenu(&mut bytes, &NewItem::Submenu(si.3))?;
        }
        let s = join(&e, &[&[SUBNODES], &[n]]);
        marker(&mut m, &s);
        let install = calc_one();
        put_calc(&mut m, &join(&s, &[&[INSTALL]]), &install);
        all.push(Item {
            bytes,
            name: None,
            install: Some(install),
            params: Vec::new(),
        });
    }
    write_table(&mut m, &e, &all)?;
    commit(file, &before, &m, storage).map_err(TableError::from)?;
    Ok(id)
}

/// *Modifier le menu personnalisé*'s OK on custom menu `id`: its name
/// (the name index follows), comment, title calculation (`None`: the
/// default title) and key `02`.
pub fn update_menu(
    file: &mut Vec<u8>,
    id: u32,
    menu: &NewMenu<'_>,
    who: Author<'_>,
    storage: Layout,
) -> Result<(), ScriptError> {
    let (before, old, e) = menu_items(file, id)?;
    let mut m = before.clone();
    if menu.name != old.name {
        let others: Vec<String> = taken(&m, MENUS, FIRST_MENU)
            .into_iter()
            .filter(|n| *n != old.name)
            .collect();
        let name =
            check_name(menu.name, others.iter().map(String::as_str)).map_err(TableError::from)?;
        let h = join(&base(MENUS), &[&[HEADER], &[NAME_INDEX]]);
        m.remove(&ItemKey::value(join(&h, &[&name_key(&old.name)])));
        let idv = id_value(id).ok_or(TableError::NoId)?;
        m.insert(ItemKey::value(join(&h, &[&name_key(&name.name)])), idv);
        set_text(&mut m, &join(&e, &[&[NAME]]), &name.name).map_err(TableError::from)?;
    }
    set_text(&mut m, &join(&e, &[&[COMMENT]]), menu.comment).map_err(TableError::from)?;
    m.insert(
        ItemKey::value(join(&e, &[&[OPTIONS]])),
        menu.options.to_vec(),
    );
    match &menu.title {
        t if *t == old.title => {}
        Some(t) => put_calc(&mut m, &join(&e, &[&[TITLE]]), t),
        None => remove_under(&mut m, &join(&e, &[&[TITLE]])),
    }
    touch(&mut m, &e, who).map_err(TableError::from)?;
    commit(file, &before, &m, storage).map_err(TableError::from)?;
    Ok(())
}

/// The item editor's OK on the item at `pos` (0-based) of custom menu
/// `menu` (§2.1, §2.3): byte 0 (`80` = separator), bit `01` of byte 3
/// (name overridden; the other bits of byte 3 are kept, so an item copied
/// from a standard menu keeps its `70`; bits `30` go with its command,
/// §2.5: `40` for an item not based on one), bytes 4–7 (the command), the
/// name calculation `05/<n>/10` (removed when `None`) and *Installer si*
/// `05/<n>/25` (`None`: the constant `1`). The sub-node link stays, and
/// so do the action's step, unless the item becomes a sub-menu (whose
/// menu takes the place of the step's reference, v1.8 §2.13), and a
/// calculation given as it is stored.
pub fn update_menu_item(
    file: &mut Vec<u8>,
    menu: u32,
    pos: usize,
    item: &NewItem,
    install: Option<Calc>,
    who: Author<'_>,
    storage: Layout,
) -> Result<(), ScriptError> {
    let (before, mut mn, e) = menu_items(file, menu)?;
    let copied = mn.items.get(pos).and_then(|i| mn.submenu_of(i)).is_some();
    let it = mn.items.get_mut(pos).ok_or(malformed("item position"))?;
    let k = it
        .sub_node()
        .and_then(key_number)
        .ok_or(malformed("item number"))?;
    let (sep, command, name) = match item {
        NewItem::Separator => (true, 0, None),
        NewItem::Submenu(_) => (false, 0, None),
        NewItem::Command { command, name } => (false, *command, name.clone()),
    };
    let was_submenu = it.submenu().is_some();
    it.bytes[0] = if sep { 0x80 } else { 0 };
    it.bytes[3] = (it.bytes[3] & !1) | u8::from(name.is_some());
    let based = match item {
        NewItem::Separator => true,
        NewItem::Submenu(id) => copied && *id != 0,
        NewItem::Command { command, .. } => *command != 0,
    };
    if !based {
        it.bytes[3] &= !SUBMENU_FROM_STANDARD;
    }
    it.bytes[4..8].copy_from_slice(&command.to_be_bytes());
    let mut m = before.clone();
    let s = join(&e, &[&[SUBNODES], &k]);
    marker(&mut m, &s);
    if matches!(item, NewItem::Submenu(_)) && !was_submenu {
        it.bytes[12..20].copy_from_slice(&DEFAULT_STEP);
        clear_step(&mut m, &s);
    } else if was_submenu {
        it.bytes[23..27].copy_from_slice(&[2, 1, 0, 0]);
    }
    set_submenu(&mut it.bytes, item)?;
    match &name {
        n if *n == it.name => {}
        Some(n) => put_calc(&mut m, &join(&s, &[&[ITEM_NAME]]), n),
        None => remove_under(&mut m, &join(&s, &[&[ITEM_NAME]])),
    }
    let install = Some(install.unwrap_or_else(calc_one));
    if let Some(c) = install.as_ref().filter(|_| install != it.install) {
        put_calc(&mut m, &join(&s, &[&[INSTALL]]), c);
    }
    it.name = name;
    it.install = install;
    write_table(&mut m, &e, &mn.items)?;
    touch(&mut m, &e, who).map_err(TableError::from)?;
    commit(file, &before, &m, storage).map_err(TableError::from)?;
    Ok(())
}

/// Byte 0 `40` and the menu's reference from byte 23 for a sub-menu (v1.6
/// §2.10: byte 25 the id; v1.8 §2.13: `02 01 <id>`, as SCR-01 §2.3.1).
fn set_submenu(b: &mut [u8; ITEM_LEN], item: &NewItem) -> Result<(), ScriptError> {
    if let NewItem::Submenu(id) = item {
        let l = lp(*id).ok_or(malformed("sub-menu id"))?;
        b[0] = 0x40;
        b[23..].fill(0);
        b[23..23 + l.len()].copy_from_slice(&l);
    }
    Ok(())
}

/// v1.6 §2.10: the item at `pos` of custom menu `menu` gets its
/// shortcut (flag `02`, byte 9 the key, byte 11 the modifiers; cleared
/// with `None`) and its action flag (`08`; the step stays as it is,
/// [`set_item_action`]). Nothing is written when the bytes do not change.
pub fn set_item_overrides(
    file: &mut Vec<u8>,
    menu: u32,
    pos: usize,
    shortcut: Option<(u8, u8)>,
    action: bool,
    who: Author<'_>,
    storage: Layout,
) -> Result<(), ScriptError> {
    let (before, mut mn, e) = menu_items(file, menu)?;
    let it = mn.items.get_mut(pos).ok_or(malformed("item position"))?;
    let was = it.bytes;
    let b = &mut it.bytes;
    let (key, mods) = shortcut.unwrap_or((0, 0));
    b[3] = (b[3] & !flag::SHORTCUT)
        | if shortcut.is_some() {
            flag::SHORTCUT
        } else {
            0
        };
    b[9] = key;
    b[11] = mods;
    b[3] = (b[3] & !flag::ACTION) | if action { flag::ACTION } else { 0 };
    if *b == was {
        return Ok(());
    }
    let mut m = before.clone();
    write_table(&mut m, &e, &mn.items)?;
    touch(&mut m, &e, who).map_err(TableError::from)?;
    commit(file, &before, &m, storage).map_err(TableError::from)?;
    Ok(())
}

/// v1.8 §2.13: the step of the action of the item at `pos` of custom menu
/// `menu`: `record`, a script step's 28 bytes (its code, parameter and
/// flags go to bytes 12–19, *Exécuter script*'s script to bytes 23–25),
/// and its options `params`, keys relative to the step's node, in the
/// item's sub-node. The step stored before goes, whatever it was; the
/// name, *Installer si* and link stay. Refused when the record has a
/// reference whose place is not known ([`step_fits`]).
pub fn set_item_action(
    file: &mut Vec<u8>,
    menu: u32,
    pos: usize,
    record: &[u8; STEP_LEN],
    params: &[crate::tree::Item],
    who: Author<'_>,
    storage: Layout,
) -> Result<(), ScriptError> {
    let reference = step_reference(record).ok_or(malformed("menu step reference"))?;
    let (before, mut mn, e) = menu_items(file, menu)?;
    let it = mn.items.get_mut(pos).ok_or(malformed("item position"))?;
    let k = it
        .sub_node()
        .and_then(key_number)
        .ok_or(malformed("item number"))?;
    let s = join(&e, &[&[SUBNODES], &k]);
    let mut m = before.clone();
    marker(&mut m, &s);
    clear_step(&mut m, &s);
    for (k, v) in params {
        if !k.full.first().is_some_and(|k| step_key(k)) {
            return Err(malformed("menu step option"));
        }
        let full = s.iter().chain(&k.full).cloned().collect();
        m.insert(ItemKey { full, kind: k.kind }, v.clone());
    }
    it.bytes[3] |= flag::ACTION;
    it.bytes[12..20].copy_from_slice(&record[20..]);
    it.bytes[23..].copy_from_slice(&reference);
    write_table(&mut m, &e, &mn.items)?;
    touch(&mut m, &e, who).map_err(TableError::from)?;
    commit(file, &before, &m, storage).map_err(TableError::from)?;
    Ok(())
}

/// v1.6 §2.10: the menu's own *Installer si*, `41/05/<id>/25`; `None`
/// (the default `1`) removes it.
pub fn set_menu_install(
    file: &mut Vec<u8>,
    id: u32,
    install: Option<&Calc>,
    who: Author<'_>,
    storage: Layout,
) -> Result<(), ScriptError> {
    let (before, old, e) = menu_items(file, id)?;
    if old.install.as_ref() == install {
        return Ok(());
    }
    let mut m = before.clone();
    let at = join(&e, &[&[INSTALL]]);
    match install {
        Some(c) => put_calc(&mut m, &at, c),
        None => remove_under(&mut m, &at),
    }
    touch(&mut m, &e, who).map_err(TableError::from)?;
    commit(file, &before, &m, storage).map_err(TableError::from)?;
    Ok(())
}

/// Puts the items of custom menu `menu` in `order`: their positions
/// (0-based), each once. Only the item table `07` changes (v1.8 §2.13,
/// M42), with the change counters of `41/01` and of the menu: each
/// 37-byte record keeps its content and its link to its own sub-node.
pub fn order_menu_items(
    file: &mut Vec<u8>,
    menu: u32,
    order: &[usize],
    who: Author<'_>,
    storage: Layout,
) -> Result<(), ScriptError> {
    let (before, mn, e) = menu_items(file, menu)?;
    if order.iter().copied().eq(0..mn.items.len()) {
        return Ok(());
    }
    let mut sorted = order.to_vec();
    sorted.sort_unstable();
    if !sorted.into_iter().eq(0..mn.items.len()) {
        return Err(malformed("item order"));
    }
    let items: Vec<Item> = order
        .iter()
        .filter_map(|&p| mn.items.get(p).cloned())
        .collect();
    let mut m = before.clone();
    write_table(&mut m, &e, &items)?;
    let h = join(&base(MENUS), &[&[HEADER]]);
    touch(&mut m, &h, who).map_err(TableError::from)?;
    touch(&mut m, &e, who).map_err(TableError::from)?;
    commit(file, &before, &m, storage).map_err(TableError::from)?;
    Ok(())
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

/// *Modifier le jeu de menus personnalisés*' OK on custom set `id`: its
/// name (the name index follows), comment and `07` (§2.3).
pub fn update_menu_set(
    file: &mut Vec<u8>,
    id: u32,
    name: &str,
    comment: &str,
    menus: &[u32],
    who: Author<'_>,
    storage: Layout,
) -> Result<(), ScriptError> {
    let before = items(file)?;
    let mut m = before.clone();
    if id <= STANDARD_SET || !ids(&m, MENU_SETS).contains(&id) {
        return Err(TableError::NotFound(id).into());
    }
    let e = entry(MENU_SETS, id)?;
    let old = get_text(&m, &join(&e, &[&[NAME]])).unwrap_or_default();
    if name != old {
        let others: Vec<String> = taken(&m, MENU_SETS, STANDARD_SET + 1)
            .into_iter()
            .filter(|n| *n != old)
            .collect();
        let new = check_name(name, others.iter().map(String::as_str)).map_err(TableError::from)?;
        let h = join(&base(MENU_SETS), &[&[HEADER], &[NAME_INDEX]]);
        m.remove(&ItemKey::value(join(&h, &[&name_key(&old)])));
        let idv = id_value(id).ok_or(TableError::NoId)?;
        m.insert(ItemKey::value(join(&h, &[&name_key(&new.name)])), idv);
        set_text(&mut m, &join(&e, &[&[NAME]]), &new.name).map_err(TableError::from)?;
    }
    set_text(&mut m, &join(&e, &[&[COMMENT]]), comment).map_err(TableError::from)?;
    let list = encode_set_menus(menus).ok_or(malformed("menu set list"))?;
    m.insert(ItemKey::value(join(&e, &[&[TABLE]])), list);
    touch(&mut m, &e, who).map_err(TableError::from)?;
    commit(file, &before, &m, storage).map_err(TableError::from)?;
    Ok(())
}

/// v1.6 §2.9 *Dupliquer*: a new set « <name> Copie » ([`copy_name`]) with set `id`'s
/// comment and menus; returns its id.
pub fn duplicate_menu_set(
    file: &mut Vec<u8>,
    id: u32,
    who: Author<'_>,
    storage: Layout,
) -> Result<u32, ScriptError> {
    let s = read_menu_sets(file)?
        .remove(&id)
        .filter(|s| !s.standard)
        .ok_or(TableError::NotFound(id))?;
    let m = crate::tables::items_under(file, &base(MENU_SETS))?;
    let name = copy_name(&s.name, &taken(&m, MENU_SETS, STANDARD_SET + 1));
    create_menu_set(file, &name, &s.comment, &s.menus, who, storage)
}

/// v1.6 §2.9 *Supprimer*: removes custom set `id` (its entry and its
/// `01`, `03`, `07` header entries). When it is the file's default set,
/// key `40/01/18` goes back to `01 01`; layouts keep their field 3.
pub fn delete_menu_set(
    file: &mut Vec<u8>,
    id: u32,
    who: Author<'_>,
    storage: Layout,
) -> Result<(), ScriptError> {
    let before = items(file)?;
    let mut m = before.clone();
    if id <= STANDARD_SET || !ids(&m, MENU_SETS).contains(&id) {
        return Err(TableError::NotFound(id).into());
    }
    let idv = id_value(id).ok_or(TableError::NoId)?;
    let id4 = id.to_be_bytes();
    let h = join(&base(MENU_SETS), &[&[HEADER]]);
    let ix = join(&h, &[&[NAME_INDEX]]);
    m.retain(|i, v| !(i.full.len() == ix.len() + 1 && i.full.starts_with(&ix) && *v == idv));
    for k in [ORDER_INDEX, PRESENT] {
        m.remove(&ItemKey::value(join(&h, &[&[k], &id4])));
    }
    remove_under(&mut m, &entry(MENU_SETS, id)?);
    if get(&m, default_set_key()).and_then(|v| crate::tables::parse_id_value(v)) == Some(id) {
        let std = id_value(STANDARD_SET).ok_or(TableError::NoId)?;
        m.insert(ItemKey::value(default_set_key()), std);
    }
    touch(&mut m, &h, who).map_err(TableError::from)?;
    commit(file, &before, &m, storage).map_err(TableError::from)?;
    Ok(())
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
    Ok(get(
        &crate::tables::items_under(file, &base(MENU_SETS))?,
        default_set_key(),
    )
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

/// The menus and the menu sets of a file as they are ([`read_state`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct State(Items);

/// The catalogs `40` and `41` (the default set included), to put back
/// with [`restore`].
pub fn read_state(file: &[u8]) -> Result<State, ScriptError> {
    let mut m = crate::tables::items_under(file, &base(MENU_SETS))?;
    m.append(&mut crate::tables::items_under(file, &base(MENUS))?);
    Ok(State(m))
}

/// Puts the menus and the menu sets back as `state` has them.
pub fn restore(file: &mut Vec<u8>, state: &State, storage: Layout) -> Result<(), ScriptError> {
    let now = read_state(file)?;
    commit(file, &now.0, &state.0, storage).map_err(TableError::from)?;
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
    /// A standard menu's own sub-menu (v1.4 §2.5; its items are not
    /// modelled): `link` names it.
    pub submenu: bool,
    /// The command's own shortcut.
    pub shortcut: Option<&'static str>,
    /// v1.6 §2.10: the overriding shortcut (key, modifiers), which wins.
    pub keys: Option<(u8, u8)>,
    /// v1.6 §2.10: the action is overridden: the item, whose
    /// [`Item::step_record`] runs instead of the command.
    pub action: Option<Item>,
    /// The standard command id (v1.5 §2.8); 0 for none.
    pub command: u32,
    /// v1.6 §2.10: the menu a sub-menu item shows (0 for none).
    pub link: u32,
    /// That menu's items when it is a custom menu.
    pub items: Vec<BarItem>,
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

type Eval<'a> = &'a dyn Fn(&Calc) -> Option<String>;

fn strip(s: &str) -> String {
    s.replace('&', "")
}

/// Installed when the result is a non-zero number; no calculation installs.
fn installed(eval: Eval<'_>, c: &Option<Calc>) -> bool {
    c.as_ref().is_none_or(|c| {
        eval(c)
            .and_then(|v| v.trim().replace(',', ".").parse::<f64>().ok())
            .is_some_and(|n| n != 0.0)
    })
}

/// A menu's title: its title calculation, else its standard menu's name
/// (§2.5), else its own name. A standard name is the interface's own, in
/// its language (LOC-02 §2.5).
fn title_of(mn: &Menu, eval: Eval<'_>) -> String {
    strip(
        &mn.title
            .as_ref()
            .and_then(eval)
            .unwrap_or_else(|| match standard_base(mn.base()) {
                Some(b) => shown(b.name),
                None if mn.standard => shown(&mn.name),
                None => mn.name.clone(),
            }),
    )
}

/// Where a menu stops opening its sub-menus.
const MAX_BAR_ITEMS: usize = 10_000;

/// The installed items of `mn`; a custom sub-menu's own items down to
/// `depth` levels (a menu holding itself stops there) while fewer than
/// [`MAX_BAR_ITEMS`] are out (`count`): damaged menus that hold each other
/// many times would never end.
fn bar_items(
    menus: &BTreeMap<u32, Menu>,
    mn: &Menu,
    eval: Eval<'_>,
    depth: u8,
    count: &mut usize,
) -> Vec<BarItem> {
    *count += mn.items.len();
    mn.items
        .iter()
        .filter(|i| installed(eval, &i.install))
        .map(|i| {
            let info = command_info(i.command());
            let link = mn.submenu_of(i).unwrap_or(0);
            // *Rechercher et remplacer*, *Orthographe*, *Activer le modèle*:
            // the application's own.
            let own = STANDARD_BASES
                .iter()
                .flat_map(|b| b.items)
                .find(|s| s.2 == StdKind::Submenu && s.3 == link);
            let target = menus.get(&link).filter(|_| link != 0);
            let name = match (&i.name, info, own) {
                _ if i.separator() => String::new(),
                (_, _, Some(s)) => shown(s.0),
                _ if link != 0 => target.map_or_else(|| shown("<inconnu>"), |t| title_of(t, eval)),
                (Some(c), _, _) => eval(c).unwrap_or_default(),
                (None, Some((n, _)), _) => shown(&strip(n)),
                (None, None, None) => shown("<inconnu>"),
            };
            let items = match target {
                Some(t) if !t.standard && depth > 0 && *count < MAX_BAR_ITEMS => {
                    bar_items(menus, t, eval, depth - 1, count)
                }
                _ => Vec::new(),
            };
            BarItem {
                name: strip(&name),
                separator: i.separator(),
                submenu: own.is_some(),
                shortcut: info.map(|(_, s)| s).filter(|_| !i.separator()),
                keys: i.shortcut().filter(|_| !i.separator()),
                action: (i.action() && !i.separator()).then(|| i.clone()),
                command: if i.separator() { 0 } else { i.command() },
                link,
                items,
            }
        })
        .collect()
}

/// The menu bar of set `set` (§2.2, §4) in the mode of `mode`
/// ([`opt::BROWSE`], [`opt::FIND`] or [`opt::PREVIEW`]): its menus in
/// order, a custom menu only when it is included in that mode (v1.4
/// §2.6) and its own *Installer si* (v1.6 §2.10) gives true, each item's
/// *Installer si* evaluated by `eval` (installed when the result is a
/// non-zero number; no calculation installs), then *Outils* (with
/// `full_access`) and *Quitter*. A menu without a title calculation shows
/// its standard menu's name (§2.5), else its own. The standard set gives
/// an empty list (not modelled).
pub fn menu_bar(
    menus: &BTreeMap<u32, Menu>,
    set: &MenuSet,
    mode: u32,
    full_access: bool,
    eval: &dyn Fn(&Calc) -> Option<String>,
) -> Vec<BarMenu> {
    if set.standard {
        return Vec::new();
    }
    let mut bar: Vec<BarMenu> = set
        .menus
        .iter()
        .filter_map(|id| menus.get(id))
        .filter(|mn| mn.standard || (mn.in_mode(mode) && installed(eval, &mn.install)))
        .map(|mn| BarMenu {
            id: mn.id,
            title: title_of(mn, eval),
            items: bar_items(menus, mn, eval, 8, &mut 0),
        })
        .collect();
    if full_access {
        let at = bar.iter().position(|b| b.id == 3).unwrap_or(bar.len());
        let tools = BarMenu {
            id: 0,
            title: shown("Outils"),
            items: Vec::new(),
        };
        bar.insert(at, tools);
    }
    if !(bar.iter()).any(|b| matches!(b.title.as_str(), "Fichier" | "File"))
        && let Some(first) = bar.first_mut()
    {
        first.items.push(BarItem {
            name: shown("Quitter"),
            separator: false,
            submenu: false,
            shortcut: Some("Ctrl+Q"),
            keys: None,
            action: None,
            command: 0,
            link: 0,
            items: Vec::new(),
        });
    }
    bar
}

// ------------------------------------------------- Install Menu Set

/// v1.4 §2.7: the step *Installer jeu de menus* (142).
///
/// Stored (v1.5 §2.7): the set's reference at bytes 6–8 (`02 01 <id>`,
/// `02 01 00` with no set), bytes 22–25 zero, flags `0008` with bit
/// [`crate::scripts::USE_AS_FILE_DEFAULT`] for `UseAsFileDefault`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallMenuSet {
    pub enabled: bool,
    /// `DisableStepCollapsed`.
    pub collapsed: bool,
    /// `UseAsFileDefault`.
    pub file_default: bool,
    /// The set id; 0 for a new step.
    pub set: u32,
    /// Its name, written in the XML (empty for a new step).
    pub name: String,
}

impl Default for InstallMenuSet {
    fn default() -> Self {
        Self {
            enabled: true,
            collapsed: false,
            file_default: false,
            set: 0,
            name: String::new(),
        }
    }
}

impl InstallMenuSet {
    /// The clipboard XML (§2.7).
    pub fn to_xml(&self) -> String {
        let tf = |b: bool| if b { "True" } else { "False" };
        format!(
            "<Step enable=\"{}\" id=\"142\" name=\"Installer jeu de menus\">\
             <UseAsFileDefault state=\"{}\"/><DisableStepCollapsed state=\"{}\"/>\
             <CustomMenuSet id=\"{}\" name=\"{}\"/></Step>",
            tf(self.enabled),
            tf(self.file_default),
            tf(self.collapsed),
            self.set,
            crate::textio::xml_escape(&self.name)
        )
    }

    /// A pasted step (alone or in a snippet); `None` for another step.
    pub fn from_xml(xml: &str) -> Option<Self> {
        let root = crate::xmlimport::parse(xml).ok()?;
        let st = std::iter::once(&root)
            .chain(root.all("Step"))
            .find(|e| e.name == "Step" && e.attr("id") == Some("142"))?;
        let child = |n: &'static str| st.all(n).next();
        let on = |n: &'static str| child(n).and_then(|e| e.attr("state")) == Some("True");
        let set = child("CustomMenuSet");
        Some(Self {
            enabled: st.attr("enable") != Some("False"),
            collapsed: on("DisableStepCollapsed"),
            file_default: on("UseAsFileDefault"),
            set: set.and_then(|e| e.attr("id")?.parse().ok()).unwrap_or(0),
            name: set
                .and_then(|e| e.attr("name"))
                .unwrap_or_default()
                .to_string(),
        })
    }

    /// The stored step.
    pub fn to_step(&self) -> crate::scripts::Step {
        let base = crate::scripts::install_menu_set();
        let flag = if self.file_default {
            crate::scripts::USE_AS_FILE_DEFAULT
        } else {
            0
        };
        crate::scripts::Step {
            enabled: self.enabled,
            reference: Some(crate::scripts::ObjRef::Object(self.set)),
            flags: base.flags | flag,
            ..base
        }
    }

    /// A stored step, the name taken from `sets`; `None` for another step.
    pub fn from_step(s: &crate::scripts::Step, sets: &BTreeMap<u32, MenuSet>) -> Option<Self> {
        if s.code != crate::scripts::INSTALL_MENU_SET {
            return None;
        }
        let set = match s.reference {
            Some(crate::scripts::ObjRef::Object(n)) => n,
            _ => 0,
        };
        Some(Self {
            enabled: s.enabled,
            collapsed: false,
            file_default: s.flags & crate::scripts::USE_AS_FILE_DEFAULT != 0,
            set,
            name: sets.get(&set).map(|x| x.name.clone()).unwrap_or_default(),
        })
    }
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
            params: Vec::new(),
        };
        assert_eq!(&b[19..25], &[0x40, 2, 1, 3, 2, 1]);
        assert_eq!(
            (it.command(), it.sub_node(), it.overridden()),
            (COPY, Some(3), false)
        );
        assert!(Item::build(true, 0, false, 128).is_none());
    }

    /// IO-07 §2.5.5: Ctrl is 4; SCH-08 §2.10: Ctrl+Maj+K is `05`.
    #[test]
    fn modifiers() {
        assert_eq!(shortcut_text(67, 4).as_deref(), Some("Ctrl+C"));
        assert_eq!(shortcut_text(0x4B, 5).as_deref(), Some("Ctrl+Maj+K"));
    }

    /// Menus that hold each other sixty times: 60^8 items if each opened.
    #[test]
    fn menus_that_multiply() {
        let to = |id: u8| {
            let mut bytes = [0u8; ITEM_LEN];
            (bytes[0], bytes[25]) = (0x40, id);
            Item {
                bytes,
                name: None,
                install: None,
                params: Vec::new(),
            }
        };
        let menu = |id: u8, other: u8| Menu {
            id: id.into(),
            items: vec![to(other); 60],
            ..Default::default()
        };
        let menus = BTreeMap::from([(1, menu(1, 2)), (2, menu(2, 1))]);
        let set = MenuSet {
            menus: vec![1],
            ..Default::default()
        };
        let bar = menu_bar(&menus, &set, opt::BROWSE, false, &constant_value);
        assert_eq!(bar[0].items[0].items.len(), 60);
        assert_eq!(bar[0].items.len(), 61, "with Quitter");
    }
}
