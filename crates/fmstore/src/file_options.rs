//! APP-02 v1.1: file options and file script triggers, key `18` of the
//! file's own root node `02` (§2.1); PRN-01 v1.12: its page setup, key `87`.
//!
//! [`FileOptions::decode`] / [`FileOptions::encode`] round-trip the value
//! byte for byte, except the 32-byte form (§2.6, O6): its missing
//! OnWindowTransaction reference and field byte read as empty, and it is
//! written back as 34 bytes. The fixed groups (🔸) are kept opaque, and so are the
//! option bits not in §2.2 ([`Flags::other`]). A reference is `00` or
//! the length-prefixed key form of SCR-01 §2.3.1 (`02 01 09` = 9, `03 02
//! 80 23` = 163); 🔸 no identifier of 128 or more was seen in this value.
//!
//! The final byte is OnWindowTransaction's « Nom de rubrique », `00` when
//! empty (🔸 deduced); anything else is kept raw in
//! [`FileOptions::transaction_field`].

use crate::scripts::{
    PAGE_SETUP, PageComm, PrintJob, ScriptError, encode_print_blocks, length_prefixed,
    print_blocks, read_cut, write_cut,
};
use crate::stream::{FileError, Key};
use crate::tables::{commit, items_under, key_number, parse_id_value};
use crate::tree::{ItemKey, lookup};
use crate::update::{Layout, UpdateError, Written, put};

/// The root node and key of the value.
pub const NODE: u8 = 0x02;
pub const KEY: u8 = 0x18;

/// Text entry (« Saisie de données », §2.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextEntry {
    /// `0400`: always the current system settings.
    System,
    /// `0200`: ask if the settings differ.
    Ask,
    /// Neither: always the file's saved settings.
    File,
}

/// The options word (§2.2). The default (`8403`) is a new file's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Flags {
    /// `8000`.
    pub default_fields: bool,
    /// `4000`.
    pub hide_toolbars: bool,
    /// `0400` / `0200`.
    pub text_entry: TextEntry,
    /// `0040` « Activer le modèle ». Written as the dialog sets it; the
    /// file opens on [`FileOptions::open_layout`] whether it is on or off
    /// (§2.6, O1–O5; 🔸 what the bit changes).
    pub switch_layout: bool,
    /// `0010` set means *no* special underline.
    pub underline_questionable: bool,
    /// `0008`.
    pub smart_quotes: bool,
    /// `0004`.
    pub ime_overwrite: bool,
    /// `0002`.
    pub roman_line_breaking: bool,
    /// `0001`.
    pub asian_line_breaking: bool,
    /// Bits not listed in §2.2, kept as read.
    pub other: u16,
}

const KNOWN: u16 = 0xC65F;

impl Default for Flags {
    fn default() -> Self {
        Self::from_word(0x8403)
    }
}

impl Flags {
    pub fn from_word(w: u16) -> Self {
        let b = |m: u16| w & m != 0;
        Self {
            default_fields: b(0x8000),
            hide_toolbars: b(0x4000),
            text_entry: if b(0x0400) {
                TextEntry::System
            } else if b(0x0200) {
                TextEntry::Ask
            } else {
                TextEntry::File
            },
            switch_layout: b(0x0040),
            underline_questionable: !b(0x0010),
            smart_quotes: b(0x0008),
            ime_overwrite: b(0x0004),
            roman_line_breaking: b(0x0002),
            asian_line_breaking: b(0x0001),
            other: w & !KNOWN,
        }
    }

    pub fn word(&self) -> u16 {
        let b = |on: bool, m: u16| if on { m } else { 0 };
        b(self.default_fields, 0x8000)
            | b(self.hide_toolbars, 0x4000)
            | match self.text_entry {
                TextEntry::System => 0x0400,
                TextEntry::Ask => 0x0200,
                TextEntry::File => 0,
            }
            | b(self.switch_layout, 0x0040)
            | b(!self.underline_questionable, 0x0010)
            | b(self.smart_quotes, 0x0008)
            | b(self.ime_overwrite, 0x0004)
            | b(self.roman_line_breaking, 0x0002)
            | b(self.asian_line_breaking, 0x0001)
            | (self.other & !KNOWN)
    }
}

/// Where the thumbnails byte is in [`FileOptions::fixed2`].
const THUMBNAILS_AT: usize = 5;

/// REC-08 v1.6 §2.7: « Générer et stocker les miniatures des images » and
/// « Stockage permanent » (else temporary). The default is a new file's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Thumbnails {
    pub generate: bool,
    pub permanent: bool,
}

impl Default for Thumbnails {
    fn default() -> Self {
        Self {
            generate: true,
            permanent: false,
        }
    }
}

/// Key `02 18` decoded (§2.1). References are script ids, except
/// [`FileOptions::open_layout`] (a layout id).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileOptions {
    /// `00 00`.
    pub lead: [u8; 2],
    pub flags: Flags,
    /// `01 01` (🔸).
    pub fixed1: [u8; 2],
    pub on_first_window_open: Option<u32>,
    pub on_last_window_close: Option<u32>,
    /// The layout the file opens on (§2.6), with [`Flags::switch_layout`]
    /// on or off; kept when it is off.
    pub open_layout: Option<u32>,
    /// `00 01 00 00 00 01 00 00 02 00` (🔸). Its second byte is not part
    /// of « Activer le modèle » (§2.6).
    pub fixed2: [u8; 10],
    pub on_window_open: Option<u32>,
    pub on_window_close: Option<u32>,
    /// `00 00 00 00` (🔸).
    pub fixed3: [u8; 4],
    pub on_file_av_player_change: Option<u32>,
    /// `00 64 00 01` (🔸).
    pub fixed4: [u8; 4],
    pub on_window_transaction: Option<u32>,
    /// OnWindowTransaction's field name, raw: `00` when empty (🔸).
    pub transaction_field: Vec<u8>,
}

impl Default for FileOptions {
    /// A new file's value with no open layout and no trigger.
    fn default() -> Self {
        Self {
            lead: [0, 0],
            flags: Flags::default(),
            fixed1: [1, 1],
            on_first_window_open: None,
            on_last_window_close: None,
            open_layout: None,
            fixed2: [0, 1, 0, 0, 0, 1, 0, 0, 2, 0],
            on_window_open: None,
            on_window_close: None,
            fixed3: [0; 4],
            on_file_av_player_change: None,
            fixed4: [0, 0x64, 0, 1],
            on_window_transaction: None,
            transaction_field: vec![0],
        }
    }
}

fn take<'a>(r: &mut &'a [u8], n: usize) -> Option<&'a [u8]> {
    let (a, b) = r.split_at_checked(n)?;
    *r = b;
    Some(a)
}

fn fixed<const N: usize>(r: &mut &[u8]) -> Option<[u8; N]> {
    take(r, N)?.try_into().ok()
}

/// A reference: `00`, or a length and an [`crate::tables::id_value`].
/// BaseCraft wrote before `01` and the plain big-endian identifier
/// (`02 01 A3`), which differs from 128 on: still read, no valid key looks
/// like it.
fn read_ref(r: &mut &[u8]) -> Option<Option<u32>> {
    let n = usize::from(*take(r, 1)?.first()?);
    if n == 0 {
        return Some(None);
    }
    let v = take(r, n)?;
    let old = || {
        let id = v
            .strip_prefix(&[1])
            .filter(|k| (1..=4).contains(&k.len()))?;
        let id = id.iter().fold(0, |a, &b| a << 8 | u32::from(b));
        key_number(id).map(|_| id)
    };
    Some(Some(parse_id_value(v).or_else(old)?))
}

/// (An identifier beyond the key numbers names no script or layout: none.)
fn write_ref(out: &mut Vec<u8>, id: Option<u32>) {
    out.extend(id.and_then(length_prefixed).unwrap_or(vec![0]));
}

impl FileOptions {
    /// Decodes key `02 18`; `None` when it does not follow §2.1. A value
    /// that ends after the `00 64 00 01` group (the 32-byte form, §2.6)
    /// has an empty OnWindowTransaction reference and field byte; older
    /// files' values end right after OnWindowClose, and have no
    /// OnFileAVPlayerChange either.
    pub fn decode(v: &[u8]) -> Option<Self> {
        let r = &mut &v[..];
        let lead = fixed(r)?;
        let w = fixed::<2>(r)?;
        let usual = Self::default();
        Some(Self {
            lead,
            flags: Flags::from_word(u16::from_be_bytes(w)),
            fixed1: fixed(r)?,
            on_first_window_open: read_ref(r)?,
            on_last_window_close: read_ref(r)?,
            open_layout: read_ref(r)?,
            fixed2: fixed(r)?,
            on_window_open: read_ref(r)?,
            on_window_close: read_ref(r)?,
            fixed3: if r.is_empty() {
                usual.fixed3
            } else {
                fixed(r)?
            },
            on_file_av_player_change: if r.is_empty() { None } else { read_ref(r)? },
            fixed4: if r.is_empty() {
                usual.fixed4
            } else {
                fixed(r)?
            },
            on_window_transaction: if r.is_empty() { None } else { read_ref(r)? },
            transaction_field: if r.is_empty() { vec![0] } else { r.to_vec() },
        })
    }

    /// REC-08 v1.6 §2.7: *Gérer les conteneurs* › *Miniatures*, the 10-byte
    /// group's 6th byte (byte 16 of the value when the open layout is
    /// set): `01` generate, temporary (default); `03` generate, permanent;
    /// `00` none.
    pub fn thumbnails(&self) -> Thumbnails {
        let b = self.fixed2[THUMBNAILS_AT];
        Thumbnails {
            generate: b & 0x01 != 0,
            permanent: b & 0x02 != 0,
        }
    }

    /// Sets [`Self::thumbnails`]; the byte's other bits are kept.
    pub fn set_thumbnails(&mut self, t: Thumbnails) {
        let b = &mut self.fixed2[THUMBNAILS_AT];
        *b = (*b & !0x03) | u8::from(t.generate) | if t.permanent { 0x02 } else { 0 };
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut out = self.lead.to_vec();
        out.extend_from_slice(&self.flags.word().to_be_bytes());
        out.extend_from_slice(&self.fixed1);
        write_ref(&mut out, self.on_first_window_open);
        write_ref(&mut out, self.on_last_window_close);
        write_ref(&mut out, self.open_layout);
        out.extend_from_slice(&self.fixed2);
        write_ref(&mut out, self.on_window_open);
        write_ref(&mut out, self.on_window_close);
        out.extend_from_slice(&self.fixed3);
        write_ref(&mut out, self.on_file_av_player_change);
        out.extend_from_slice(&self.fixed4);
        write_ref(&mut out, self.on_window_transaction);
        out.extend_from_slice(&self.transaction_field);
        out
    }
}

/// Reads key `02 18`: `Ok(None)` when absent or not decodable.
pub fn read_file_options(file: &[u8]) -> Result<Option<FileOptions>, FileError> {
    Ok(lookup(file, &[vec![NODE]], &[KEY])?.and_then(|v| FileOptions::decode(&v)))
}

/// Writes key `02 18`.
pub fn write_file_options(
    file: &mut Vec<u8>,
    o: &FileOptions,
    layout: Layout,
) -> Result<Written, UpdateError> {
    put(
        file,
        ItemKey::value(vec![vec![NODE], vec![KEY]]),
        o.encode(),
        layout,
    )
}

/// LOC-03 §2.2: « Signaler les mots douteux par un soulignement spécial »
/// in the raw value, byte 3 bit `10` *set* when off. `None` when the value
/// is shorter than 4 bytes.
pub fn underline_questionable(v: &[u8]) -> Option<bool> {
    v.get(3).map(|b| b & 0x10 == 0)
}

/// Sets the underline option in the raw value, every other byte kept.
/// `false` when the value is shorter than 4 bytes.
pub fn set_underline_questionable(v: &mut [u8], on: bool) -> bool {
    let Some(b) = v.get_mut(3) else {
        return false;
    };
    *b = if on { *b & !0x10 } else { *b | 0x10 };
    true
}

/// Reads the underline option from key `02 18`: `Ok(None)` when absent.
pub fn read_underline_questionable(file: &[u8]) -> Result<Option<bool>, FileError> {
    Ok(lookup(file, &[vec![NODE]], &[KEY])?.and_then(|v| underline_questionable(&v)))
}

/// Sets the underline option in key `02 18`, every other byte kept:
/// `Ok(None)` when the key is absent or too short (nothing written).
pub fn write_underline_questionable(
    file: &mut Vec<u8>,
    on: bool,
    layout: Layout,
) -> Result<Option<Written>, UpdateError> {
    let Some(mut v) = lookup(file, &[vec![NODE]], &[KEY])? else {
        return Ok(None);
    };
    if !set_underline_questionable(&mut v, on) {
        return Ok(None);
    }
    let key = ItemKey::value(vec![vec![NODE], vec![KEY]]);
    put(file, key, v, layout).map(Some)
}

/// PRN-01 v1.12 §2.8.1: `02/87`, the file's page setup.
fn page_setup_node() -> [Key; 2] {
    [vec![NODE], vec![PAGE_SETUP]]
}

/// The file's page setup, key `02 87`: `None` when absent or damaged.
pub fn read_page_setup(file: &[u8]) -> Option<PageComm> {
    PageComm::of_value(&page_setup_value(file)?)
}

/// Whether the file's page setup is a Mac's ([`PageComm::of_mac`]).
pub fn has_mac_page_setup(file: &[u8]) -> bool {
    page_setup_value(file).is_some_and(|v| PageComm::of_mac(&v))
}

fn page_setup_value(file: &[u8]) -> Option<Vec<u8>> {
    let at = page_setup_node();
    read_cut(&items_under(file, &at).ok()?, &at).ok()?
}

/// Sets the file's paper (upright, `w` × `h` points) and orientation in
/// key `02 87`: its `Comm` block alone changes; the others (`W_PM`, the
/// printer's settings) are kept as they are, unread. A file without the
/// key, or with a damaged one, gets `Comm` alone (🔸 not seen in a file
/// of FileMaker's). A paper of no possible size is not written.
pub fn write_page_setup(
    file: &mut Vec<u8>,
    size: (f32, f32),
    landscape: bool,
    layout: Layout,
) -> Result<(), ScriptError> {
    write_page_margins(file, size, landscape, None, layout)
}

/// [`write_page_setup`] with these [`PageComm::margins`]; `None`: those the
/// file has. Margins that leave no room on the paper are not written.
pub fn write_page_margins(
    file: &mut Vec<u8>,
    (w, h): (f32, f32),
    landscape: bool,
    margins: Option<[f32; 4]>,
    layout: Layout,
) -> Result<(), ScriptError> {
    let at = page_setup_node();
    let before = items_under(file, &at)?;
    let mut blocks = read_cut(&before, &at)
        .ok()
        .flatten()
        .and_then(|v| print_blocks(&v))
        .unwrap_or_default();
    let old = blocks.iter().position(|(t, _)| *t == PrintJob::TAG);
    let comm = old
        .and_then(|i| PageComm::parse(&blocks[i].1))
        .unwrap_or_default()
        .with(w, h, landscape)
        .ok_or(ScriptError::Malformed("paper size"))?;
    let comm = margins
        .and_then(|m| comm.with_margins(m))
        .unwrap_or(comm)
        .encode();
    match old {
        Some(i) => blocks[i].1 = comm,
        None => blocks.insert(0, (PrintJob::TAG, comm)),
    }
    let mut after = before.clone();
    write_cut(&mut after, &at, &encode_print_blocks(&blocks))?;
    commit(file, &before, &after, layout)?;
    Ok(())
}

impl TextEntry {
    /// The LOC-01 *Data entry* choice this stands for.
    pub fn option(self) -> fmlocale::DataEntryOption {
        match self {
            TextEntry::System => fmlocale::DataEntryOption::AlwaysSystem,
            TextEntry::Ask => fmlocale::DataEntryOption::Ask,
            TextEntry::File => fmlocale::DataEntryOption::AlwaysFile,
        }
    }
}

/// LOC-01 v1.3 §2.4.1: the *Data entry* choice in the raw value, byte 2:
/// bit `04` system (`84`), bit `02` ask (`82`), neither file (`80`).
/// `None` when the value is shorter than 4 bytes.
pub fn data_entry(v: &[u8]) -> Option<TextEntry> {
    let w = v.get(2..4)?;
    Some(Flags::from_word(u16::from_be_bytes([w[0], w[1]])).text_entry)
}

/// Sets the *Data entry* choice in the raw value, every other bit and
/// byte kept. `false` when the value is shorter than 4 bytes.
pub fn set_data_entry(v: &mut [u8], e: TextEntry) -> bool {
    let Some(w) = v.get_mut(2..4) else {
        return false;
    };
    let mut f = Flags::from_word(u16::from_be_bytes([w[0], w[1]]));
    f.text_entry = e;
    w.copy_from_slice(&f.word().to_be_bytes());
    true
}

/// Reads the *Data entry* choice from key `02 18`: `Ok(None)` when absent.
pub fn read_data_entry(file: &[u8]) -> Result<Option<TextEntry>, FileError> {
    Ok(lookup(file, &[vec![NODE]], &[KEY])?.and_then(|v| data_entry(&v)))
}

/// Sets the *Data entry* choice in key `02 18`, every other byte kept:
/// `Ok(None)` when the key is absent or too short (nothing written).
/// Key `02 06` is left alone: [`set_data_entry_choice`] writes both.
pub fn write_data_entry(
    file: &mut Vec<u8>,
    e: TextEntry,
    layout: Layout,
) -> Result<Option<Written>, UpdateError> {
    let Some(mut v) = lookup(file, &[vec![NODE]], &[KEY])? else {
        return Ok(None);
    };
    if !set_data_entry(&mut v, e) {
        return Ok(None);
    }
    let key = ItemKey::value(vec![vec![NODE], vec![KEY]]);
    put(file, key, v, layout).map(Some)
}

/// Key `06` of root node `02`, which also holds the *Data entry* choice.
pub const KEY_06: u8 = 0x06;

/// LOC-01 v1.3 §2.4.1: byte 17 (from 0) of key `02 06` (46 bytes).
pub const DATA_ENTRY_06_AT: usize = 17;

/// LOC-01 v1.3 §2.4.1: byte 17 of key `02 06` has bit `04` set (`05`) for
/// the system's settings *and* for « Ask », clear (`01`) for the file's.
/// 🔸 It likely reflects the effective state, so only « file » clears it.
/// `None` when the value is shorter than 18 bytes.
pub fn data_entry_06(v: &[u8]) -> Option<bool> {
    v.get(DATA_ENTRY_06_AT).map(|b| b & 0x04 != 0)
}

/// Sets bit `04` of byte 17 of key `02 06`'s value, every other bit and
/// byte kept. `false` when the value is shorter than 18 bytes.
pub fn set_data_entry_06(v: &mut [u8], system: bool) -> bool {
    let Some(b) = v.get_mut(DATA_ENTRY_06_AT) else {
        return false;
    };
    *b = if system { *b | 0x04 } else { *b & !0x04 };
    true
}

/// LOC-01 v1.3 §2.4.1: writes the *Data entry* choice consistently in both
/// places: key `02 18` byte 2 (`84` / `80` / `82`) and key `02 06` byte 17
/// (`05` / `01` / `05`), every other byte kept. A key that is absent or
/// too short is skipped; `Ok(false)` when nothing could be written.
pub fn set_data_entry_choice(
    file: &mut Vec<u8>,
    e: TextEntry,
    layout: Layout,
) -> Result<bool, UpdateError> {
    let mut done = write_data_entry(file, e, layout)?.is_some();
    if let Some(mut v) = lookup(file, &[vec![NODE]], &[KEY_06])?
        && set_data_entry_06(&mut v, e != TextEntry::File)
    {
        put(
            file,
            ItemKey::value(vec![vec![NODE], vec![KEY_06]]),
            v,
            layout,
        )?;
        done = true;
    }
    Ok(done)
}
