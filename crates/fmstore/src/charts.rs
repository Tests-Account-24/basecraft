//! CHT-01 v1.1: charts, their definition and storage; CHT-02 v1.7: the
//! settings block.
//!
//! - A chart is a kind-13 object (as the web viewer) whose field 11.1 is
//!   `CHRT` ([`CHRT`]); [`Object::type_code`] / [`Object::typed`] tell
//!   the two apart.
//! - Its calculations are the numbered sub-nodes of the object's node
//!   `05/<object>` ([`TITLE`] … [`SERIES_NAME`] …), each one level down in
//!   `<sub>/05` with the CAL-42a keys `04`, `05`, `06`; an empty one has
//!   no sub-node. The series at list position *p* of *n* (§2.4):
//!   [`y_data`]`(p)`, [`series_name`]`(p)`, and for *Bulles*
//!   [`bubble_x`], [`bubble_radius`], [`bubble_labels`]; [`insert_series`]
//!   renumbers them all from the final list ([`series_calcs`]).
//! - Its settings block is `8B/000A`: key `00` = the length, keys `01`,
//!   `02`, … the parts ([`Settings`]), with typed accessors for every byte
//!   of CHT-02 §2.2; every setter keeps all other bytes.
//! - [`Settings::default_block`]: annex A with its 46 theme bytes filled
//!   from a [`ChartTheme`]; [`add_chart`] uses it when given no template.
//! - [`Settings::add_y_series`] / [`Settings::remove_y_series`]: the 75
//!   bytes of §2.3; [`add_series`] / [`remove_series`] also write the
//!   sub-nodes.
//! - [`series`]: categories, and one value list per Y series, from
//!   records through a caller's evaluator. No drawing.
//!
//! CHT-02 choices, each 🔸 or silent in the spec:
//! - the series part (one-series bytes 296–382) is three lists, each a
//!   4-byte count and that many 25-byte records (deduced from annexes A
//!   and B and C49, which it fits byte for byte): the dialog grows the
//!   three (75 bytes a series), a chart made from XML only the first (25).
//!   Offsets follow the lists' own counts, not the block's length, which
//!   can be the same for both (1 185 bytes: two series or four);
//! - a block with something else in it (a tick increment's record 🔸) is
//!   read, and edited, only where the offsets are certain:
//!   every other getter gives `None`, every other setter refuses;
//! - series 3 and beyond (🔸 extrapolated): one more record at the end of
//!   every list the dialog grows; only the last series is removed;
//! - BaseCraft 0.1 took §2.3's « same shape » for the same bytes and
//!   inserted them 3 bytes out of step with annex B in the second and third
//!   lists: those blocks are still read, and put right by the first edit;
//! - v1.2 §2.4: bytes 121… hold the related occurrence reference and the
//!   related sort, in every block (annex A: `02 01 00 00000000`); every
//!   offset after 121 is placed from the parsed lengths, then the series
//!   shift is `(len − 1 110 − related growth) / 75`; an unparsable part
//!   counts as the default 7 bytes;
//! - v1.3 §2.4: the related sort's first field is indexed at key `0000`
//!   of node `8B` (beside `000A`): its field reference then `00 01`
//!   (🔸 meaning), [`sort_index_key`]; [`update_chart`] writes it from the
//!   block's sort, and empties a key already there when unsorted (a
//!   missing key stays missing); byte 7's other bits (§2.5) are kept by
//!   every setter;
//! - [`series`] refuses [`Source::Related`]; [`series_related`] takes the
//!   related records from the caller, sorted here by the block's sort
//!   through the caller's per-criterion comparison.
//!
//! - v1.7 §2.8: the calculations are numbered through the three series
//!   lists of the block, two for each record (data and name; X; radius and
//!   labels), then the X axis' minimum and maximum (kept, not used), one
//!   not seen, and the Y axis' ([`Chart::y_limit_subs`]). What follows the
//!   lists moves as a whole when they grow;
//!
//! CHT-01 choices, each 🔸 or silent in the spec:
//! Choices, each 🔸 or silent in the spec:
//! - v1.1: a calculation is read from `<sub>/05/{04,05,06}` or, failing
//!   that, the flat `<sub>/{04,05,06}` BaseCraft wrote before v1.1; it is
//!   always written in the first form; key `04` is kept when present,
//!   else written `01 00`;
//! - v1.1 §2.4: *n* is the block's series count from its length
//!   ([`Settings::series_count`]), or without a block the consecutive Y
//!   pairs; the unseen slot `0006 + 2n + 2(p − 1)` (🔸) moves with its
//!   series; an inserted series still appends its 75 block bytes at the
//!   end, numbered *n + 1* (🔸 the block's order for a series inserted in
//!   the middle is not observed);
//! - the settings length key keeps the width it was read with (`0456`
//!   was 2 bytes); a copied block keeps the template's piece sizes; a
//!   block read as a single value is written back as one;
//! - byte 872 (« changed with *Bulles* ») has no known values: it is never
//!   written;
//! - the found set gives one category per record (« one column per
//!   record »; the summary-group display is not decoded); the current
//!   record's data is split at returns (CR or LF) and paired by position.

use std::cmp::Ordering;

use crate::layouts::{
    self, Block, Bounds, NewObject, OBJ_FLAGS, OBJ_WEB_VIEWER, Object, Place, Value, WEBV,
};
use crate::occurrences::{lp, take_lp};
use crate::relations::DESCENDING;
use crate::scripts::{Calc, ScriptError, SortEntry};
use crate::stream::{FullKey, Key};
use crate::tables::{
    Author, Items, TableError, commit, get, items, join, key_number, remove_under,
};
use crate::tree::ItemKey;
use crate::update::Layout as Storage;

/// 11.1 of a chart: `CHRT` read big-endian.
pub const CHRT: u64 = 0x4348_5254;
/// 11.3 of a chart (🔸).
pub const CHART_FIELD3: u64 = 19;
/// §2.1: width and height after insertion.
pub const DEFAULT_WIDTH: f64 = 400.0;
pub const DEFAULT_HEIGHT: f64 = 200.0;
/// §2.3: the settings block's length.
pub const SETTINGS_LEN: usize = 1110;

/// Calculation sub-nodes of a chart's node (§2.3).
pub const TITLE: u16 = 0x0000;
pub const X_TITLE: u16 = 0x0001;
pub const Y_TITLE: u16 = 0x0002;
pub const X_DATA: u16 = 0x0003;
/// Never seen (v1.1 §2.3, not the bubble size): kept as found.
pub const SUB_0004: u16 = 0x0004;
pub const Y_DATA: u16 = 0x0005;
pub const SERIES_NAME: u16 = 0x0006;

const PER_OBJECT: u8 = 0x05;
const SETTINGS: [&[u8]; 2] = [&[0x8B], &[0x00, 0x0A]];
/// v1.3 §2.4: the related sort's field index key, beside [`SETTINGS`].
const SORT_INDEX: [&[u8]; 2] = [&[0x8B], &[0x00, 0x00]];
const BYTE_KIND: usize = 11;
const BYTE_SOURCE: usize = 120;
const BYTE_POINTS: usize = 448;
/// v1.2 §2.4: the related occurrence reference, then the sort.
const BYTE_RELATED: usize = 121;
/// `02 01 00` (no table) + a zero count.
const RELATED_REF: usize = 3;
const RELATED_DEFAULT: usize = 7;
/// v1.2 §2.5: byte 7's bits, and the pie's decimal count: offset 24 of
/// the first number format, 474 in one-series offsets (the spec's 549 is
/// in its two-series block, annex B: 549 − 75).
const LABELS_ON: u8 = 0x01;
const REAL_VALUES: u8 = 0x02;
const PERCENTAGES: u8 = 0x04;
const BYTE_DECIMALS: usize = 474;
const PIECE: usize = 1000;

/// CHT-02 annex A: the default block, `..` = a theme byte (§2.1).
const ANNEX_A: [&str; 35] = [
    "00 00 00 02 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 .. 00 00 00 00 00 00 00 00",
    "00 00 00 01 00 00 00 00 00 00 00 02 .. .. .. FF FF FF FF FF 00 00 01 00 00 00 00 00 00 00 00 0D",
    "3F B7 00 .. 00 00 00 0B .. .. .. FF 00 00 00 00 01 .. .. .. FF 00 00 00 00 00 00 00 00 00 00 00",
    "01 00 00 00 00 00 00 00 02 .. .. .. FF FF FF FF FF 00 00 00 03 00 00 00 02 02 01 00 00 00 00 00",
    "00 00 00 00 00 00 00 0D 3F B7 00 .. 00 00 00 13 .. .. .. FF 00 00 00 00 00 02 00 01 00 10 00 00",
    "00 00 00 00 00 00 00 00 00 00 01 01 00 00 00 0D 3F B7 00 .. 00 00 00 0C .. .. .. FF 00 00 00 00",
    "00 00 00 00 0D 3F B7 00 .. 00 00 00 0F .. .. .. FF 00 00 00 00 00 02 00 01 00 10 00 00 00 00 00",
    "00 00 00 00 00 00 00 01 01 00 00 00 0D 3F B7 00 .. 00 00 00 0C .. .. .. FF 00 00 00 00 00 00 00",
    "00 0D 3F B7 00 .. 00 00 00 0F .. .. .. FF 00 00 00 00 01 00 00 00 00 00 00 00 0D 3F B7 00 .. 00",
    "00 00 0B .. .. .. FF 00 00 00 00 01 00 00 00 01 00 00 00 00 00 00 00 0D 3F B7 00 .. 00 00 00 0B",
    ".. .. .. FF 00 00 00 00 01 00 00 00 01 00 00 00 00 00 00 00 0D 00 00 00 00 00 00 00 0C 00 00 00",
    "FF 00 00 00 00 01 00 00 00 01 00 00 00 00 00 00 00 0D 00 00 00 00 00 00 00 0C 00 00 00 FF 00 00",
    "00 00 00 01 01 00 00 00 00 01 01 00 00 00 00 00 00 00 01 AA AA AA FF 00 00 00 01 66 66 66 FF 00",
    "00 00 02 38 79 A3 FF D8 92 41 FF 00 00 00 00 0D 3F B7 00 .. 00 00 00 0C .. .. .. FF 00 00 00 00",
    "00 00 01 00 00 20 AC 00 00 00 00 00 00 00 00 00 00 20 2F 00 2C 00 00 00 00 00 02 00 00 00 00 00",
    "00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00",
    "2F 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00",
    "00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00",
    "00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 88 00 00 00 00 00 3A 00 00 00",
    "00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00",
    "00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 01 00 01 00 00 20 AC 00 00 00 00 00",
    "00 00 00 00 00 20 2F 00 2C 00 00 00 00 00 02 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00",
    "00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 2F 00 00 00 00 00 00 00 00 00 00 00",
    "00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00",
    "00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00",
    "00 00 00 00 00 00 00 00 00 00 88 00 00 00 00 00 3A 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00",
    "00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00",
    "00 00 00 00 00 00 00 00 00 00 01 00 00 20 AC 00 00 00 00 00 00 00 00 00 00 20 2F 00 2C 00 00 00",
    "00 00 02 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00",
    "00 00 00 00 00 00 00 00 2F 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00",
    "00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00",
    "00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 88 00",
    "00 00 00 00 3A 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00",
    "00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 01 00 00 00",
    "01 00 00 00 00 00 00 00 0D 00 00 00 00 00 00 00 0C 00 00 00 FF 00",
];

/// CHT-02 annex A as bytes, masked ones 0, and their offsets.
pub fn annex_a() -> (Vec<u8>, Vec<usize>) {
    let toks = ANNEX_A.iter().flat_map(|l| l.split_whitespace());
    let bytes = toks
        .clone()
        .map(|t| u8::from_str_radix(t, 16).unwrap_or(0))
        .collect();
    let masked = toks
        .enumerate()
        .filter(|(_, t)| *t == "..")
        .map(|(i, _)| i)
        .collect();
    (bytes, masked)
}

/// CHT-02 §2.2: the nine text styles (`0D 3F B7 00`, font, `00 00 00`,
/// size, RGBA) of a one-series block, in stored order ([`TextRole`]).
pub const TEXT_STYLES: [usize; 9] = [63, 135, 175, 196, 236, 257, 282, 311, 431];
/// The start of a style record: `B7` everywhere but in the series added
/// from XML (§2.6).
const STYLE_MAGIC: [[u8; 4]; 2] = [[0x0D, 0x3F, 0xB7, 0x00], [0x0D, 0x3F, 0xB6, 0x00]];

/// v1.4 §2.6: the text each of [`TEXT_STYLES`] draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextRole {
    Legend,
    Title,
    XLabels,
    XTitle,
    YLabels,
    YTitle,
    XSeriesTitle,
    SeriesTitle,
    DataLabels,
}
/// §2.2: the three number-format sections, raw (🔸 X axis, Y axis,
/// data labels), as one-series offset ranges.
pub const NUMBER_FORMATS: [(usize, usize); 3] = [(450, 650), (650, 872), (872, 1094)];
/// §2.3: where the series entries go, in one-series offsets.
const SERIES_A: usize = 332;
const SERIES_B: usize = 358;
const ENTRY: usize = 25;
/// The three series lists (module notes): where the first starts, where
/// the last ends, and where the first one's first record ends.
const LISTS: usize = 296;
const LISTS_END: usize = 383;
const FIRST_RECORD_END: usize = 325;
/// The most Y series read: byte 299 holds the count.
const MAX_SERIES: usize = 255;
/// Where the X axis' own part starts, just after the title's style: a
/// record in it would move what follows.
const X_AXIS: usize = 148;
/// §2.3: the bytes one more Y series adds.
pub const SERIES_GROWTH: usize = 75;

const BYTE_LABELS: usize = 7;
const BYTE_SHADED: usize = 15;
const BYTE_3D: usize = 19;
const BYTE_THEME: usize = 23;
/// Kind, gradient type, linear direction, radial centre.
const BYTES_BACKGROUND: [usize; 4] = [27, 31, 35, 39];
/// The legend's, the same (v1.5 §2.8 for the centre).
const BYTES_LEGEND_BG: [usize; 4] = [88, 92, 96, 100];
/// Colour 1, then a gradient's second (v1.5 §2.8).
const RGBA_BACKGROUND: [usize; 2] = [44, 48];
const BYTE_FRAME_WIDTH: usize = 54;
const BYTE_LEGEND_POS: usize = 55;
const BYTE_LEGEND: usize = 59;
const BYTE_FRAME: usize = 80;
const RGBA_FRAME: usize = 81;
const RGBA_LEGEND_BG: [usize; 2] = [105, 109];
const BYTE_ANGLE: usize = 161;
const BYTE_Y_ANGLE: usize = 222;
const BYTE_SERIES: usize = 299;
/// v1.4 §2.6: the Y axis' flags, then its format type and decimals.
const BYTE_Y_FLAGS: usize = 392;
const Y_MINIMUM: u8 = 0x10;
const Y_MAXIMUM: u8 = 0x20;
const Y_LOG: u8 = 0x04;
/// Major, minor tick increment: a record follows the flags (🔸 grammar).
const Y_INCREMENTS: u8 = 0x03;
const BYTE_Y_FORMAT: usize = 660;
const BYTE_Y_DECIMALS: usize = 686;
const BYTE_GRID: usize = 398;
const MAJOR_GRID: u8 = 0x02;
const MINOR_GRID: u8 = 0x01;
/// The minor grid's, then the major one's (v1.5 §2.8).
const RGBA_GRID: [usize; 2] = [403, 411];

pub type Rgb = [u8; 3];
pub type Rgba = [u8; 4];

/// Data sub-node of Y series `k` (from 1): `0005 + 2(k − 1)`.
pub fn y_data(k: u16) -> u16 {
    Y_DATA + 2 * k.saturating_sub(1)
}

/// Name sub-node of Y series `k` (from 1): `0006 + 2(k − 1)`.
pub fn series_name(k: u16) -> u16 {
    SERIES_NAME + 2 * k.saturating_sub(1)
}

/// v1.1 §2.4, *Bulles*: X data of the series at position `p` of `n`,
/// `0005 + 2n + 2(p − 1)`.
pub fn bubble_x(n: u16, p: u16) -> u16 {
    y_data(p) + 2 * n
}

/// 🔸 the unseen slot after each *Bulles* X data, `0006 + 2n + 2(p − 1)`.
pub fn bubble_unseen(n: u16, p: u16) -> u16 {
    series_name(p) + 2 * n
}

/// *Bulles* radius (*Données du rayon*), `0005 + 4n + 2(p − 1)`.
pub fn bubble_radius(n: u16, p: u16) -> u16 {
    y_data(p) + 4 * n
}

/// *Bulles* labels (*Données des étiquettes*), `0006 + 4n + 2(p − 1)`.
pub fn bubble_labels(n: u16, p: u16) -> u16 {
    series_name(p) + 4 * n
}

/// v1.1 §2.4: the calculations of one series, by position in the list.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SeriesCalcs {
    pub data: Option<Calc>,
    pub name: Option<Calc>,
    /// *Bulles* X data, radius and labels.
    pub x: Option<Calc>,
    pub radius: Option<Calc>,
    pub labels: Option<Calc>,
    /// 🔸 [`bubble_unseen`], kept with its series.
    pub unseen: Option<Calc>,
}

impl SeriesCalcs {
    /// The numbers of series `p` in lists of `n` records; `None` past the
    /// end of a list.
    fn slots(n: [u16; 3], p: u16) -> [Option<u16>; 6] {
        let x = y_data(n[0] + 1);
        let radius = x + 2 * n[1];
        let at = |base: u16, len: u16| (p <= len).then(|| base + 2 * (p - 1));
        [
            at(Y_DATA, n[0]),
            at(SERIES_NAME, n[0]),
            at(x, n[1]),
            at(x + 1, n[1]),
            at(radius, n[2]),
            at(radius + 1, n[2]),
        ]
    }

    fn calcs(&self) -> [&Option<Calc>; 6] {
        [
            &self.data,
            &self.name,
            &self.x,
            &self.unseen,
            &self.radius,
            &self.labels,
        ]
    }
}

/// The sub-node of each calculation of `list`, in lists of the same length
/// (the dialog's form, v1.1 §2.4).
pub fn series_calcs(list: &[SeriesCalcs]) -> Vec<(u16, Calc)> {
    let n = u16::try_from(list.len()).unwrap_or(u16::MAX);
    numbered(list, [n; 3]).unwrap_or_default()
}

/// [`series_calcs`] in lists of `n` records; `None` when a calculation has
/// no place in them, or there are more than a block can count.
fn numbered(list: &[SeriesCalcs], n: [u16; 3]) -> Option<Vec<(u16, Calc)>> {
    if n.iter().any(|&n| usize::from(n) > MAX_SERIES) {
        return None;
    }
    let mut v = vec![];
    for (p, s) in (1u16..).zip(list) {
        for (k, c) in SeriesCalcs::slots(n, p).into_iter().zip(s.calcs()) {
            if let Some(c) = c {
                v.push((k?, c.clone()));
            }
        }
    }
    v.sort_by_key(|x| x.0);
    Some(v)
}

/// The 46 bytes of a default block that come from the layout theme
/// (CHT-02 §2.1). FileMaker's own values are deliberately not known.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChartTheme {
    /// Byte 23, the colour theme's index in the dialog's list.
    pub colour_theme: u8,
    /// Bytes 44–46, the chart background.
    pub background: Rgb,
    /// Bytes 81–83, the legend frame.
    pub frame: Rgb,
    /// Bytes 105–107, the legend background.
    pub legend_background: Rgb,
    /// RGB of each of [`TEXT_STYLES`].
    pub text: [Rgb; 9],
    /// The font byte of each of [`TEXT_STYLES`] (🔸 meaning).
    pub fonts: [u8; 9],
}

impl ChartTheme {
    /// BaseCraft's own neutral theme: white backgrounds, dark grey frame
    /// and text, colour theme 0, font byte 0 (🔸).
    pub fn basecraft_default() -> Self {
        Self {
            colour_theme: 0,
            background: [0xFF; 3],
            frame: [0x44; 3],
            legend_background: [0xFF; 3],
            text: [[0x33; 3]; 9],
            fonts: [0; 9],
        }
    }

    /// The 46 (offset, value) pairs, in offset order.
    pub fn bytes(&self) -> Vec<(usize, u8)> {
        let rgb = |at: usize, c: Rgb| (at..at + 3).zip(c);
        let mut v = vec![(BYTE_THEME, self.colour_theme)];
        v.extend(rgb(RGBA_BACKGROUND[0], self.background));
        v.extend(rgb(RGBA_FRAME, self.frame));
        v.extend(rgb(RGBA_LEGEND_BG[0], self.legend_background));
        for ((&at, c), &f) in TEXT_STYLES.iter().zip(self.text).zip(&self.fonts) {
            v.push((at + 4, f));
            v.extend(rgb(at + 9, c));
        }
        v.sort_unstable();
        v
    }
}

/// v1.4 §2.6: a gradient's type and direction: the linear ones, then the
/// radial ones by their centre, each in stored order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gradient {
    UpperLeftToLowerRight,
    LowerLeftToUpperRight,
    UpDown,
    LeftRight,
    FromLowerLeft,
    FromLowerRight,
    FromUpperLeft,
    FromUpperRight,
}

impl Gradient {
    pub const ALL: [Self; 8] = [
        Self::UpperLeftToLowerRight,
        Self::LowerLeftToUpperRight,
        Self::UpDown,
        Self::LeftRight,
        Self::FromLowerLeft,
        Self::FromLowerRight,
        Self::FromUpperLeft,
        Self::FromUpperRight,
    ];

    pub fn radial(self) -> bool {
        self as u8 >= 4
    }

    /// The direction (linear) or centre (radial) byte.
    fn place(self) -> u8 {
        self as u8 % 4
    }

    fn from_codes(kind: u8, place: u8) -> Option<Self> {
        (kind < 2 && place < 4).then(|| Self::ALL[usize::from(4 * kind + place)])
    }
}

/// v1.4 §2.6 bytes 27, 31, 35 and 39 (chart), 88, 92, 96 and 100 (legend).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Background {
    /// *Fond plein*: 0.
    Solid,
    /// *Transparent*: 2.
    Transparent,
    /// 1.
    Gradient(Gradient),
    /// Another kind, or a gradient whose codes are not known; the kind.
    Other(u8),
}

/// §2.2 byte 55.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LegendPosition {
    Top,
    Bottom,
    Left,
    Right,
    Other(u8),
}

impl LegendPosition {
    pub fn code(self) -> u8 {
        match self {
            Self::Top => 0,
            Self::Bottom => 1,
            Self::Left => 2,
            Self::Right => 3,
            Self::Other(c) => c,
        }
    }

    pub fn from_code(c: u8) -> Self {
        match c {
            0 => Self::Top,
            1 => Self::Bottom,
            2 => Self::Left,
            3 => Self::Right,
            _ => Self::Other(c),
        }
    }
}

/// §2.2 byte 80, the legend frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LegendFrame {
    None,
    Rectangle,
    Rounded,
    Other(u8),
}

impl LegendFrame {
    pub fn code(self) -> u8 {
        match self {
            Self::None => 0,
            Self::Rectangle => 1,
            Self::Rounded => 2,
            Self::Other(c) => c,
        }
    }

    pub fn from_code(c: u8) -> Self {
        match c {
            0 => Self::None,
            1 => Self::Rectangle,
            2 => Self::Rounded,
            _ => Self::Other(c),
        }
    }
}

/// v1.4 §2.6 bytes 448 (X axis) and 660 (Y axis).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FormatType {
    /// *Texte*, no format.
    Text,
    Number,
    Date,
    Time,
    Timestamp,
    Other(u8),
}

impl FormatType {
    pub fn code(self) -> u8 {
        match self {
            Self::Text => 0,
            Self::Number => 1,
            Self::Date => 2,
            Self::Time => 4,
            Self::Timestamp => 8,
            Self::Other(c) => c,
        }
    }

    pub fn from_code(c: u8) -> Self {
        match c {
            0 => Self::Text,
            1 => Self::Number,
            2 => Self::Date,
            4 => Self::Time,
            8 => Self::Timestamp,
            _ => Self::Other(c),
        }
    }
}

/// A §2.2 text-style record (13 bytes).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextStyle {
    /// The theme byte (🔸 a font).
    pub font: u8,
    /// 1 = bold (§2.6; 🔸 checked on the title only).
    pub face: u8,
    pub size: u8,
    pub rgba: Rgba,
}

/// The record a new series gets in each list (§2.3, annex B).
const NEW_RECORD: [u8; ENTRY] = {
    let mut e = [0u8; ENTRY];
    e[3] = 1;
    e[11] = 0x0D;
    e[19] = 0x0C;
    e[23] = 0xFF;
    e
};

/// The 25 bytes BaseCraft 0.1 inserted for series `k`.
fn old_entry(k: u8) -> [u8; ENTRY] {
    let mut e = [0u8; ENTRY];
    e[4] = 0x0D;
    e[12] = 0x0C;
    e[16] = 0xFF;
    e[21] = k;
    e
}

/// Where the parts of a block are ([`Settings::shape`]).
struct Shape {
    /// The related reference and the whole related part (§2.4); `None`
    /// when unreadable.
    related: Option<(usize, usize)>,
    /// Records in each series list.
    lists: Option<[usize; 3]>,
    /// The extra bytes before what follows the lists, when the rest of the
    /// block has nothing that would move it.
    tail: Option<usize>,
}

/// What a kind-13 object is, by its 11.1 code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Typed {
    WebViewer,
    Chart,
    Other([u8; 4]),
}

impl Object {
    /// 11.1 of a kind-13 object as its four ASCII bytes.
    pub fn type_code(&self) -> Option<[u8; 4]> {
        if self.kind != OBJ_WEB_VIEWER {
            return None;
        }
        u32::try_from(self.record.block(11)?.int(1)?)
            .ok()
            .map(u32::to_be_bytes)
    }

    pub fn typed(&self) -> Option<Typed> {
        let c = self.type_code()?;
        Some(match u64::from(u32::from_be_bytes(c)) {
            WEBV => Typed::WebViewer,
            CHRT => Typed::Chart,
            _ => Typed::Other(c),
        })
    }
}

/// §2.2: byte 11.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChartKind {
    Column,
    Bar,
    Line,
    Area,
    Pie,
    PositiveNegativeColumn,
    StackedColumn,
    StackedBar,
    Bubble,
    Scatter,
    Other(u8),
}

impl ChartKind {
    pub fn code(self) -> u8 {
        match self {
            Self::Column => 0,
            Self::Bar => 1,
            Self::Line => 2,
            Self::Area => 3,
            Self::Pie => 4,
            Self::PositiveNegativeColumn => 5,
            Self::StackedColumn => 6,
            Self::StackedBar => 7,
            Self::Bubble => 8,
            Self::Scatter => 9,
            Self::Other(c) => c,
        }
    }

    pub fn from_code(c: u8) -> Self {
        [
            Self::Column,
            Self::Bar,
            Self::Line,
            Self::Area,
            Self::Pie,
            Self::PositiveNegativeColumn,
            Self::StackedColumn,
            Self::StackedBar,
            Self::Bubble,
            Self::Scatter,
        ]
        .get(usize::from(c))
        .copied()
        .unwrap_or(Self::Other(c))
    }
}

/// §2.3: byte 120.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// 1: *Enregistrement actuel (données délimitées)*.
    CurrentRecord,
    /// 2: *Jeu d'enregistrements trouvés actuel*.
    FoundSet,
    /// 3 (CHT-02 D11): *Enregistrements liés*.
    Related,
    Other(u8),
}

impl Source {
    pub fn code(self) -> u8 {
        match self {
            Self::CurrentRecord => 1,
            Self::FoundSet => 2,
            Self::Related => 3,
            Self::Other(c) => c,
        }
    }

    pub fn from_code(c: u8) -> Self {
        match c {
            1 => Self::CurrentRecord,
            2 => Self::FoundSet,
            3 => Self::Related,
            _ => Self::Other(c),
        }
    }
}

/// The settings block `8B/000A`, kept byte for byte.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    pub bytes: Vec<u8>,
    /// Width of key `00` (0 = stored as one value).
    len_width: usize,
    /// Size of each part `01`, `02`, … as read.
    pieces: Vec<usize>,
}

impl Settings {
    /// A block of `bytes`, cut as observed (2-byte length, 1 000-byte
    /// parts 🔸).
    pub fn new(bytes: Vec<u8>) -> Self {
        let pieces = bytes.chunks(PIECE).map(<[u8]>::len).collect();
        Self {
            bytes,
            len_width: 2,
            pieces,
        }
    }

    pub fn kind(&self) -> Option<ChartKind> {
        self.bytes.get(BYTE_KIND).map(|&c| ChartKind::from_code(c))
    }

    pub fn source(&self) -> Option<Source> {
        self.bytes.get(BYTE_SOURCE).map(|&c| Source::from_code(c))
    }

    /// CHT-D1 R5: whether the related records are taken in the block's own
    /// sort, when it has one.
    pub fn sorts_related(&self) -> bool {
        self.source_option(1)
    }

    /// CHT-D1 R5, R9: one point per group of a sorted source.
    pub fn per_group(&self) -> bool {
        let old = self.bytes.len() < SETTINGS_LEN;
        let related = old && self.source() == Some(Source::Related) && self.sorts_related();
        self.source_option(2) && !related
    }

    fn source_option(&self, bit: u8) -> bool {
        self.bytes
            .get(BYTE_SOURCE - 4)
            .is_some_and(|b| b & bit != 0)
    }

    /// Byte 11, and byte 448 = 1 for Scatter and Bubble, 0 when leaving
    /// them (between two other types the X format stays).
    pub fn set_kind(&mut self, k: ChartKind) -> Result<(), ChartError> {
        let points = |k| matches!(k, ChartKind::Scatter | ChartKind::Bubble);
        if points(k) || self.kind().is_some_and(points) {
            self.put(BYTE_POINTS, u8::from(points(k)))?;
        }
        self.put(BYTE_KIND, k.code())
    }

    /// Byte 120.
    pub fn set_source(&mut self, s: Source) -> Result<(), ChartError> {
        self.put(BYTE_SOURCE, s.code())
    }

    /// CHT-02 annex A with `theme`'s 46 bytes (§2.1), cut as [`Self::new`].
    pub fn default_block(theme: &ChartTheme) -> Self {
        let (mut b, _) = annex_a();
        for (at, v) in theme.bytes() {
            if let Some(x) = b.get_mut(at) {
                *x = v;
            }
        }
        Self::new(b)
    }

    /// Bytes 121…: (occurrence, sort, reference length, whole length).
    fn related_part(&self) -> Option<(u32, Vec<SortEntry>, usize, usize)> {
        let all = self.bytes.get(BYTE_RELATED..)?;
        let (occ, r) = take_lp(all)?;
        let ref_len = all.len() - r.len();
        let (n, mut r) = r.split_first_chunk::<4>()?;
        let mut sort = vec![];
        for _ in 0..u32::from_be_bytes(*n) {
            let (e, rest) = SortEntry::take(r)?;
            sort.push(e);
            r = rest;
        }
        Some((occ, sort, ref_len, all.len() - r.len()))
    }

    /// `k`, the series BaseCraft 0.1 added to a block of `len` more bytes
    /// than one series, when it is exactly as it wrote it: entries 2 … k + 1
    /// at 332, each of them twice at 358.
    fn old_series(&self, grow: usize) -> Option<usize> {
        let more = self.bytes.len().checked_sub(SETTINGS_LEN + grow)?;
        let k = more / SERIES_GROWTH;
        if !more.is_multiple_of(SERIES_GROWTH) || !(1..MAX_SERIES).contains(&k) {
            return None;
        }
        let b = self.bytes.get(grow..)?;
        let entries = |at: usize, n: usize| {
            b.get(at..at + n * k * ENTRY).is_some_and(|v| {
                v.chunks(ENTRY)
                    .enumerate()
                    .all(|(i, e)| e == old_entry((i / n + 2) as u8))
            })
        };
        let ok = usize::from(*b.get(BYTE_SERIES)?) == k + 1
            && entries(SERIES_A, 1)
            && entries(SERIES_B + ENTRY * k, 2);
        ok.then_some(k)
    }

    /// Puts [`Self::old_series`] right: the same series, in FileMaker's
    /// lists.
    fn repair(&mut self) {
        let Some((_, t)) = self.shape().related else {
            return;
        };
        let g = t - RELATED_DEFAULT;
        let Some(k) = self.old_series(g) else { return };
        let b = SERIES_B + ENTRY * k + g;
        let mut s = self.clone();
        s.bytes.drain(b..b + 2 * ENTRY * k);
        s.bytes.drain(SERIES_A + g..SERIES_A + ENTRY * k + g);
        s.bytes[BYTE_SERIES + g] = 1;
        if (0..k).all(|_| s.add_y_series().is_ok()) {
            *self = s;
        }
    }

    /// The records of each series list, the lists starting at `at`.
    fn lists(&self, mut at: usize) -> Option<[usize; 3]> {
        let mut n = [0; 3];
        for n in &mut n {
            let c = self.bytes.get(at..at + 4)?;
            *n = usize::try_from(u32::from_be_bytes(c.try_into().ok()?)).ok()?;
            if !(1..=MAX_SERIES).contains(n) {
                return None;
            }
            let records = self.bytes.get(at + 4..at + 4 + *n * ENTRY)?;
            if records.chunks(ENTRY).any(|r| r[8..12] != [0, 0, 0, 0x0D]) {
                return None;
            }
            at += 4 + *n * ENTRY;
        }
        n[1..].iter().all(|x| *x == 1 || *x == n[0]).then_some(n)
    }

    fn shape(&self) -> Shape {
        let related = self.related_part().map(|p| (p.2, p.3));
        let mut s = Shape {
            related,
            lists: None,
            tail: None,
        };
        let Some((_, t)) = related.filter(|r| r.1 >= RELATED_DEFAULT) else {
            s.related = None;
            return s;
        };
        let grow = t - RELATED_DEFAULT;
        if let Some(k) = self.old_series(grow) {
            s.tail = Some(grow + SERIES_GROWTH * k);
            return s;
        }
        s.lists = self.lists(LISTS + grow);
        let Some(n) = s.lists else { return s };
        let more = grow + ENTRY * (n.iter().sum::<usize>() - 3);
        let plain = self
            .bytes
            .get(BYTE_Y_FLAGS + more)
            .is_some_and(|f| f & Y_INCREMENTS == 0);
        s.tail = (plain && self.bytes.len() == SETTINGS_LEN + more).then_some(more);
        s
    }

    /// Where the one-series offset `base` is in this block (§2.3, §2.4);
    /// `None` when something not understood may have moved it.
    fn at(&self, base: usize) -> Option<usize> {
        if base < BYTE_RELATED {
            return Some(base);
        }
        let s = self.shape();
        let (r, t) = s.related?;
        if base < BYTE_RELATED + RELATED_DEFAULT {
            // The sort count follows the reference.
            let after = base >= BYTE_RELATED + RELATED_REF;
            return Some(if after { base + r - RELATED_REF } else { base });
        }
        let grow = t - RELATED_DEFAULT;
        if base < X_AXIS || (base < FIRST_RECORD_END && (s.lists.is_some() || s.tail.is_some())) {
            return Some(base + grow);
        }
        if base >= LISTS_END {
            // The flags come before any increment's record.
            let flags = |n: [usize; 3]| grow + ENTRY * (n.iter().sum::<usize>() - 3);
            let more = s.tail.or_else(|| {
                let n = s.lists.filter(|_| base <= BYTE_Y_FLAGS)?;
                Some(flags(n))
            })?;
            return Some(base + more);
        }
        None
    }

    /// v1.2 §2.4: the related table occurrence, `None` for `<inconnu>`
    /// (`02 01 00`) or an unreadable part.
    pub fn related_table(&self) -> Option<u32> {
        self.related_part().map(|p| p.0).filter(|&o| o != 0)
    }

    /// Rewrites the reference at 121 (`None` = `02 01 00`); the rest
    /// shifts.
    pub fn set_related_table(&mut self, occ: Option<u32>) -> Result<(), ChartError> {
        let (_, _, r, _) = self.related_part().ok_or(ChartError::ShortSettings)?;
        let v = lp(occ.unwrap_or(0)).ok_or(ChartError::ShortSettings)?;
        self.bytes.splice(BYTE_RELATED..BYTE_RELATED + r, v);
        Ok(())
    }

    /// v1.2 §2.4: the related sort criteria (LAY-02 §2.6 entries).
    pub fn related_sort(&self) -> Option<Vec<SortEntry>> {
        self.related_part().map(|p| p.1)
    }

    /// Rewrites the count and entries after the reference; the rest
    /// shifts.
    pub fn set_related_sort(&mut self, sort: &[SortEntry]) -> Result<(), ChartError> {
        let (_, _, r, t) = self.related_part().ok_or(ChartError::ShortSettings)?;
        let n = u32::try_from(sort.len()).map_err(|_| ChartError::ShortSettings)?;
        let mut v = n.to_be_bytes().to_vec();
        for e in sort {
            e.encode(&mut v).ok_or(ChartError::ShortSettings)?;
        }
        self.bytes.splice(BYTE_RELATED + r..BYTE_RELATED + t, v);
        Ok(())
    }

    fn byte(&self, base: usize) -> Option<u8> {
        self.bytes.get(self.at(base)?).copied()
    }

    fn put(&mut self, base: usize, v: u8) -> Result<(), ChartError> {
        self.put_range(base, &[v])
    }

    fn range(&self, base: usize, len: usize) -> Option<&[u8]> {
        let at = self.at(base)?;
        self.bytes.get(at..at + len)
    }

    fn put_range(&mut self, base: usize, v: &[u8]) -> Result<(), ChartError> {
        self.repair();
        let at = self.at(base).ok_or(ChartError::ShortSettings)?;
        self.bytes
            .get_mut(at..at + v.len())
            .ok_or(ChartError::ShortSettings)?
            .copy_from_slice(v);
        Ok(())
    }

    fn rgba(&self, base: usize) -> Option<Rgba> {
        self.range(base, 4)?.try_into().ok()
    }

    fn flag(&self, base: usize) -> Option<bool> {
        self.byte(base).map(|b| b != 0)
    }

    fn bit(&self, base: usize, m: u8) -> Option<bool> {
        self.byte(base).map(|b| b & m != 0)
    }

    fn set_bit(&mut self, base: usize, m: u8, on: bool) -> Result<(), ChartError> {
        let b = self.byte(base).ok_or(ChartError::ShortSettings)?;
        self.put(base, if on { b | m } else { b & !m })
    }

    /// Byte 7 bit `01`: « Afficher les points de données sur le
    /// graphique », for a pie « Afficher les valeurs sur le graphique ».
    pub fn data_labels(&self) -> Option<bool> {
        self.bit(BYTE_LABELS, LABELS_ON)
    }

    pub fn set_data_labels(&mut self, on: bool) -> Result<(), ChartError> {
        self.set_bit(BYTE_LABELS, LABELS_ON, on)
    }

    /// Byte 7 bit `02`: the pie's *Valeurs réelles* (its *Type de
    /// données* and *Format* 🔸).
    pub fn real_values(&self) -> Option<bool> {
        self.bit(BYTE_LABELS, REAL_VALUES)
    }

    pub fn set_real_values(&mut self, on: bool) -> Result<(), ChartError> {
        self.set_bit(BYTE_LABELS, REAL_VALUES, on)
    }

    /// Byte 7 bit `04`: the pie's *Pourcentages*.
    pub fn percentages(&self) -> Option<bool> {
        self.bit(BYTE_LABELS, PERCENTAGES)
    }

    pub fn set_percentages(&mut self, on: bool) -> Result<(), ChartError> {
        self.set_bit(BYTE_LABELS, PERCENTAGES, on)
    }

    /// The pie's *Nombre fixe de décimales* (§2.2: byte 474 of a
    /// one-series block; 549 in a two-series one).
    pub fn decimals(&self) -> Option<u8> {
        self.byte(BYTE_DECIMALS)
    }

    pub fn set_decimals(&mut self, n: u8) -> Result<(), ChartError> {
        self.put(BYTE_DECIMALS, n)
    }

    /// Byte 15: *Ombré* (else *Plein*).
    pub fn shaded(&self) -> Option<bool> {
        self.flag(BYTE_SHADED)
    }

    pub fn set_shaded(&mut self, on: bool) -> Result<(), ChartError> {
        self.put(BYTE_SHADED, u8::from(on))
    }

    /// Byte 19: *3D* (else *Plat*).
    pub fn three_d(&self) -> Option<bool> {
        self.flag(BYTE_3D)
    }

    pub fn set_three_d(&mut self, on: bool) -> Result<(), ChartError> {
        self.put(BYTE_3D, u8::from(on))
    }

    /// Byte 23: the colour theme's index (*Couleurs FileMaker* = 0).
    pub fn colour_theme(&self) -> Option<u8> {
        self.byte(BYTE_THEME)
    }

    /// The whole 32-bit word is written: a value not known may use the
    /// other bytes.
    pub fn set_colour_theme(&mut self, i: u8) -> Result<(), ChartError> {
        for at in BYTE_THEME - 3..BYTE_THEME {
            self.put(at, 0)?;
        }
        self.put(BYTE_THEME, i)
    }

    fn fill(&self, at: [usize; 4]) -> Option<Background> {
        let [kind, radial, linear, centre] = at;
        Some(match self.byte(kind)? {
            0 => Background::Solid,
            2 => Background::Transparent,
            1 => {
                let radial = self.byte(radial)?;
                let place = self.byte(if radial == 1 { centre } else { linear })?;
                Gradient::from_codes(radial, place)
                    .map_or(Background::Other(1), Background::Gradient)
            }
            k => Background::Other(k),
        })
    }

    fn set_gradient(&mut self, at: [usize; 4], g: Gradient) -> Result<(), ChartError> {
        let [kind, radial, linear, centre] = at;
        self.put(kind, 1)?;
        self.put(radial, u8::from(g.radial()))?;
        self.put(if g.radial() { centre } else { linear }, g.place())
    }

    /// Bytes 27, 31, 35 and 39.
    pub fn background(&self) -> Option<Background> {
        self.fill(BYTES_BACKGROUND)
    }

    /// *Fond plein* is stored 27 = 0, 35 = 1, *Transparent* 2, 0 (§2.2).
    pub fn set_background(&mut self, bg: Background) -> Result<(), ChartError> {
        let [kind, _, linear, _] = BYTES_BACKGROUND;
        match bg {
            Background::Solid => {
                self.put(kind, 0)?;
                self.put(linear, 1)
            }
            Background::Transparent => {
                self.put(kind, 2)?;
                self.put(linear, 0)
            }
            Background::Gradient(g) => self.set_gradient(BYTES_BACKGROUND, g),
            Background::Other(_) => Err(ChartError::ShortSettings),
        }
    }

    /// Bytes 88, 92, 96 and 100.
    pub fn legend_fill(&self) -> Option<Background> {
        self.fill(BYTES_LEGEND_BG)
    }

    pub fn set_legend_fill(&mut self, bg: Background) -> Result<(), ChartError> {
        match bg {
            Background::Solid => self.put(BYTES_LEGEND_BG[0], 0),
            Background::Transparent => self.put(BYTES_LEGEND_BG[0], 2),
            Background::Gradient(g) => self.set_gradient(BYTES_LEGEND_BG, g),
            Background::Other(_) => Err(ChartError::ShortSettings),
        }
    }

    /// Bytes 44–47: colour 1.
    pub fn background_colour(&self) -> Option<Rgba> {
        self.rgba(RGBA_BACKGROUND[0])
    }

    pub fn set_background_colour(&mut self, c: Rgba) -> Result<(), ChartError> {
        self.put_range(RGBA_BACKGROUND[0], &c)
    }

    /// Bytes 48–51: the colour a gradient ends in; a solid fill does not
    /// use it.
    pub fn background_colour_2(&self) -> Option<Rgba> {
        self.rgba(RGBA_BACKGROUND[1])
    }

    pub fn set_background_colour_2(&mut self, c: Rgba) -> Result<(), ChartError> {
        self.put_range(RGBA_BACKGROUND[1], &c)
    }

    /// Byte 55.
    pub fn legend_position(&self) -> Option<LegendPosition> {
        self.byte(BYTE_LEGEND_POS).map(LegendPosition::from_code)
    }

    pub fn set_legend_position(&mut self, p: LegendPosition) -> Result<(), ChartError> {
        self.put(BYTE_LEGEND_POS, p.code())
    }

    /// Byte 59: « Afficher la légende ».
    pub fn legend(&self) -> Option<bool> {
        self.flag(BYTE_LEGEND)
    }

    pub fn set_legend(&mut self, on: bool) -> Result<(), ChartError> {
        self.put(BYTE_LEGEND, u8::from(on))
    }

    /// Byte 80.
    pub fn legend_frame(&self) -> Option<LegendFrame> {
        self.byte(BYTE_FRAME).map(LegendFrame::from_code)
    }

    pub fn set_legend_frame(&mut self, f: LegendFrame) -> Result<(), ChartError> {
        self.put(BYTE_FRAME, f.code())
    }

    /// Byte 54: the legend frame's width, 1 to 9 points.
    pub fn legend_frame_width(&self) -> Option<u8> {
        self.byte(BYTE_FRAME_WIDTH)
    }

    pub fn set_legend_frame_width(&mut self, w: u8) -> Result<(), ChartError> {
        if !(1..=9).contains(&w) {
            return Err(ChartError::ShortSettings);
        }
        self.put(BYTE_FRAME_WIDTH, w)
    }

    /// Bytes 81–84.
    pub fn legend_frame_colour(&self) -> Option<Rgba> {
        self.rgba(RGBA_FRAME)
    }

    pub fn set_legend_frame_colour(&mut self, c: Rgba) -> Result<(), ChartError> {
        self.put_range(RGBA_FRAME, &c)
    }

    /// Bytes 105–108: colour 1.
    pub fn legend_background(&self) -> Option<Rgba> {
        self.rgba(RGBA_LEGEND_BG[0])
    }

    pub fn set_legend_background(&mut self, c: Rgba) -> Result<(), ChartError> {
        self.put_range(RGBA_LEGEND_BG[0], &c)
    }

    /// Bytes 109–112, as [`Self::background_colour_2`].
    pub fn legend_background_2(&self) -> Option<Rgba> {
        self.rgba(RGBA_LEGEND_BG[1])
    }

    pub fn set_legend_background_2(&mut self, c: Rgba) -> Result<(), ChartError> {
        self.put_range(RGBA_LEGEND_BG[1], &c)
    }

    /// Byte 161: the X-axis label angle.
    pub fn x_label_angle(&self) -> Option<u8> {
        self.byte(BYTE_ANGLE)
    }

    pub fn set_x_label_angle(&mut self, a: u8) -> Result<(), ChartError> {
        self.put(BYTE_ANGLE, a)
    }

    /// Byte 222: the Y-axis label angle.
    pub fn y_label_angle(&self) -> Option<u8> {
        self.byte(BYTE_Y_ANGLE)
    }

    pub fn set_y_label_angle(&mut self, a: u8) -> Result<(), ChartError> {
        self.put(BYTE_Y_ANGLE, a)
    }

    /// Byte 392 bit `10`: the Y axis has a minimum, whose calculation
    /// [`Chart::y_limits`] gives.
    pub fn y_minimum(&self) -> Option<bool> {
        self.bit(BYTE_Y_FLAGS, Y_MINIMUM)
    }

    pub fn set_y_minimum(&mut self, on: bool) -> Result<(), ChartError> {
        self.set_bit(BYTE_Y_FLAGS, Y_MINIMUM, on)
    }

    /// Byte 392 bit `20`: a maximum, as [`Self::y_minimum`].
    pub fn y_maximum(&self) -> Option<bool> {
        self.bit(BYTE_Y_FLAGS, Y_MAXIMUM)
    }

    pub fn set_y_maximum(&mut self, on: bool) -> Result<(), ChartError> {
        self.set_bit(BYTE_Y_FLAGS, Y_MAXIMUM, on)
    }

    /// Byte 392 bit `04`: a logarithmic Y scale.
    pub fn y_log(&self) -> Option<bool> {
        self.bit(BYTE_Y_FLAGS, Y_LOG)
    }

    pub fn set_y_log(&mut self, on: bool) -> Result<(), ChartError> {
        self.set_bit(BYTE_Y_FLAGS, Y_LOG, on)
    }

    /// Byte 448. Scatter and Bubble hold *Nombre* ([`Self::set_kind`]).
    pub fn x_format(&self) -> Option<FormatType> {
        self.byte(BYTE_POINTS).map(FormatType::from_code)
    }

    pub fn set_x_format(&mut self, f: FormatType) -> Result<(), ChartError> {
        self.put(BYTE_POINTS, f.code())
    }

    /// Byte 660.
    pub fn y_format(&self) -> Option<FormatType> {
        self.byte(BYTE_Y_FORMAT).map(FormatType::from_code)
    }

    pub fn set_y_format(&mut self, f: FormatType) -> Result<(), ChartError> {
        self.put(BYTE_Y_FORMAT, f.code())
    }

    /// Byte 686: the Y axis' decimal places.
    pub fn y_decimals(&self) -> Option<u8> {
        self.byte(BYTE_Y_DECIMALS)
    }

    pub fn set_y_decimals(&mut self, n: u8) -> Result<(), ChartError> {
        self.put(BYTE_Y_DECIMALS, n)
    }

    /// The records of each series list (v1.5 §2.8), those of an old block
    /// ([`Self::old_series`]) as its repair makes them; `None` when the
    /// lists cannot be read.
    fn list_counts(&self) -> Option<[u16; 3]> {
        let s = self.shape();
        let old = || {
            let k = self.old_series(s.related?.1 - RELATED_DEFAULT)?;
            Some([k + 1; 3])
        };
        let n = s.lists.or_else(old)?;
        // At most `MAX_SERIES` each.
        Some(n.map(|n| n as u16))
    }

    /// v1.1 §2.4's *n*: the first series list's count.
    pub fn series_count(&self) -> Option<u16> {
        self.list_counts().map(|n| n[0])
    }

    /// Byte 299: the number of Y series.
    pub fn y_series(&self) -> Option<u8> {
        self.byte(BYTE_SERIES)
    }

    /// Byte 398 bit `02`: *Quadrillage principal*.
    pub fn major_grid(&self) -> Option<bool> {
        self.bit(BYTE_GRID, MAJOR_GRID)
    }

    pub fn set_major_grid(&mut self, on: bool) -> Result<(), ChartError> {
        self.set_bit(BYTE_GRID, MAJOR_GRID, on)
    }

    /// Byte 398 bit `01`: the minor grid.
    pub fn minor_grid(&self) -> Option<bool> {
        self.bit(BYTE_GRID, MINOR_GRID)
    }

    pub fn set_minor_grid(&mut self, on: bool) -> Result<(), ChartError> {
        self.set_bit(BYTE_GRID, MINOR_GRID, on)
    }

    /// Bytes 403–406, the minor grid's, and 411–414, the major one's.
    pub fn grid_colours(&self) -> Option<[Rgba; 2]> {
        Some([self.rgba(RGBA_GRID[0])?, self.rgba(RGBA_GRID[1])?])
    }

    pub fn set_grid_colours(&mut self, c: [Rgba; 2]) -> Result<(), ChartError> {
        self.put_range(RGBA_GRID[0], &c[0])?;
        self.put_range(RGBA_GRID[1], &c[1])
    }

    /// Text style `i` of [`TEXT_STYLES`], if its record is there.
    pub fn text_style(&self, i: usize) -> Option<TextStyle> {
        let r = self.range(*TEXT_STYLES.get(i)?, 13)?;
        STYLE_MAGIC
            .iter()
            .any(|m| r.starts_with(m))
            .then_some(TextStyle {
                font: *r.get(4)?,
                face: *r.get(6)?,
                size: *r.get(8)?,
                rgba: r.get(9..13)?.try_into().ok()?,
            })
    }

    /// The style of a role (§2.6).
    pub fn text(&self, role: TextRole) -> Option<TextStyle> {
        self.text_style(role as usize)
    }

    /// Every text style found, in [`TEXT_STYLES`] order.
    pub fn text_styles(&self) -> Vec<TextStyle> {
        (0..TEXT_STYLES.len())
            .filter_map(|i| self.text_style(i))
            .collect()
    }

    /// Writes font, face, size and RGBA of text style `i`; its record must be
    /// there.
    pub fn set_text_style(&mut self, i: usize, t: TextStyle) -> Result<(), ChartError> {
        self.text_style(i).ok_or(ChartError::ShortSettings)?;
        let base = TEXT_STYLES[i];
        self.put(base + 4, t.font)?;
        self.put(base + 6, t.face)?;
        self.put(base + 8, t.size)?;
        self.put_range(base + 9, &t.rgba)
    }

    /// Number-format section `i` (0–2), raw (🔸).
    pub fn number_format(&self, i: usize) -> Option<&[u8]> {
        let (a, b) = *NUMBER_FORMATS.get(i)?;
        self.range(a, b - a)
    }

    /// Replaces section `i` with `v`, of the same length.
    pub fn set_number_format(&mut self, i: usize, v: &[u8]) -> Result<(), ChartError> {
        let (a, b) = *NUMBER_FORMATS.get(i).ok_or(ChartError::ShortSettings)?;
        if v.len() != b - a {
            return Err(ChartError::ShortSettings);
        }
        self.put_range(a, v)
    }

    /// The series lists of a wholly understood block, and where they start.
    fn own_lists(&self) -> Result<(usize, [usize; 3]), ChartError> {
        let s = self.shape();
        match (s.related, s.lists, s.tail) {
            (Some((_, t)), Some(n), Some(_)) => Ok((LISTS + t - RELATED_DEFAULT, n)),
            _ => Err(ChartError::ShortSettings),
        }
    }

    /// §2.3: one more Y series: a record at the end of every list as long
    /// as the first (all three in the dialog's form, 75 bytes; the first
    /// only in the XML's, 25) and its count; returns the new series'
    /// number. Beyond 2 series 🔸 (module notes).
    pub fn add_y_series(&mut self) -> Result<u16, ChartError> {
        self.repair();
        let (mut at, n) = self.own_lists()?;
        let new = u8::try_from(n[0] + 1).map_err(|_| ChartError::ShortSettings)?;
        for c in n {
            let end = at + 4 + c * ENTRY;
            if c == n[0] {
                self.bytes.splice(end..end, NEW_RECORD);
                self.bytes[at + 3] = new;
                at += ENTRY;
            }
            at += 4 + c * ENTRY;
        }
        Ok(u16::from(new))
    }

    /// Removes the last Y series' records and counts; returns the removed
    /// series' number. Needs 2 series or more.
    pub fn remove_y_series(&mut self) -> Result<u16, ChartError> {
        self.repair();
        let (mut at, n) = self.own_lists()?;
        let last = u8::try_from(n[0]).map_err(|_| ChartError::ShortSettings)?;
        if last < 2 {
            return Err(ChartError::ShortSettings);
        }
        for c in n {
            let mut end = at + 4 + c * ENTRY;
            if c == n[0] {
                self.bytes.drain(end - ENTRY..end);
                self.bytes[at + 3] = last - 1;
                end -= ENTRY;
            }
            at = end;
        }
        Ok(u16::from(last))
    }
}

/// A chart object (§2.3).
#[derive(Debug, Clone, PartialEq)]
pub struct Chart {
    pub object: Object,
    /// Sub-node number ([`TITLE`] … [`SERIES_NAME`]) → calculation.
    pub calcs: Vec<(u16, Calc)>,
    pub settings: Option<Settings>,
    /// `8B/0000` (v1.3 §2.4): the related sort's field index key, as
    /// stored; `None` when absent.
    pub sort_index: Option<Vec<u8>>,
}

impl Chart {
    pub fn calc(&self, sub: u16) -> Option<&Calc> {
        self.calcs.iter().find(|c| c.0 == sub).map(|c| &c.1)
    }

    /// §2.4's *n*: the block's count, else the consecutive Y pairs.
    pub fn series_count(&self) -> u16 {
        let block = self.settings.as_ref().and_then(Settings::series_count);
        block.unwrap_or_else(|| {
            (2..=MAX_SERIES as u16)
                .take_while(|&k| self.calc(y_data(k)).or(self.calc(series_name(k))).is_some())
                .last()
                .unwrap_or(1)
        })
    }

    fn list_counts(&self) -> [u16; 3] {
        let own = self.settings.as_ref().and_then(Settings::list_counts);
        own.unwrap_or_else(|| [self.series_count().min(MAX_SERIES as u16); 3])
    }

    /// The first number after the series' own.
    fn series_end(&self) -> u16 {
        Y_DATA + 2 * self.list_counts().iter().sum::<u16>()
    }

    /// v1.7 §2.8: where the Y axis' minimum and maximum are.
    pub fn y_limit_subs(&self) -> [u16; 2] {
        let end = self.series_end();
        [end + 3, end + 4]
    }

    /// The calculations of the Y axis' minimum and maximum, where their flag
    /// is set.
    pub fn y_limits(&self) -> [Option<&Calc>; 2] {
        let s = self.settings.as_ref();
        let [min, max] = self.y_limit_subs();
        let of = |on: Option<bool>, sub| self.calc(sub).filter(|_| on == Some(true));
        [
            of(s.and_then(Settings::y_minimum), min),
            of(s.and_then(Settings::y_maximum), max),
        ]
    }

    /// Replaces the series with `list`'s: the block's records and the
    /// calculations, renumbered (§2.4). The calculations after the series'
    /// (the axis limits) move with them. Refused, and nothing changed, when
    /// the block's lists have no place for one of the calculations.
    pub fn set_series(&mut self, list: &[SeriesCalcs]) -> Result<(), ChartError> {
        let mut new = self.clone();
        let blocks = usize::from(self.series_count());
        if blocks != list.len() {
            let s = new.settings.as_mut().ok_or(ChartError::ShortSettings)?;
            for _ in blocks..list.len() {
                s.add_y_series()?;
            }
            for _ in list.len()..blocks {
                s.remove_y_series()?;
            }
        }
        let own = numbered(list, new.list_counts()).ok_or(ChartError::ShortSettings)?;
        let (old_end, new_end) = (self.series_end(), new.series_end());
        new.calcs.retain(|c| !(Y_DATA..old_end).contains(&c.0));
        for c in new.calcs.iter_mut().filter(|c| c.0 >= old_end) {
            c.0 = (c.0 - old_end)
                .checked_add(new_end)
                .ok_or(ChartError::ShortSettings)?;
        }
        for (sub, c) in own {
            new.set_calc(sub, Some(c));
        }
        *self = new;
        Ok(())
    }

    /// The series in list order (§2.4).
    pub fn series_list(&self) -> Vec<SeriesCalcs> {
        let n = self.list_counts();
        (1..=n[0])
            .map(|p| {
                let [data, name, x, unseen, radius, labels] =
                    SeriesCalcs::slots(n, p).map(|k| self.calc(k?).cloned());
                SeriesCalcs {
                    data,
                    name,
                    x,
                    radius,
                    labels,
                    unseen,
                }
            })
            .collect()
    }
}

impl Chart {
    /// A chart not yet in a file at `b`: [`chart_record`], no
    /// calculations, `settings`.
    pub fn new(b: Bounds, settings: Settings) -> Result<Self, ChartError> {
        Ok(Self {
            object: layouts::object_from_record(&chart_record(b))?,
            calcs: vec![],
            settings: Some(settings),
            sort_index: None,
        })
    }

    /// Sets or removes (`None`) the calculation of sub-node `sub`.
    pub fn set_calc(&mut self, sub: u16, c: Option<Calc>) {
        self.calcs.retain(|x| x.0 != sub);
        if let Some(c) = c {
            self.calcs.push((sub, c));
            self.calcs.sort_by_key(|x| x.0);
        }
    }
}

/// What [`add_chart`] writes besides the template's block.
#[derive(Debug, Clone, PartialEq)]
pub struct ChartDef {
    pub kind: ChartKind,
    pub source: Source,
    /// Sub-node → calculation; an empty title is simply absent.
    pub calcs: Vec<(u16, Calc)>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ChartError {
    NotAChart(u32),
    /// The settings block is shorter than a byte to set, or holds something
    /// not understood that may have moved it, or has a single series to
    /// remove, or the value has no known code.
    ShortSettings,
    /// [`series`] for a source not specified (related records 🔸).
    UnsupportedSource(Source),
    Script(ScriptError),
}

impl From<ScriptError> for ChartError {
    fn from(e: ScriptError) -> Self {
        Self::Script(e)
    }
}

impl From<TableError> for ChartError {
    fn from(e: TableError) -> Self {
        Self::Script(e.into())
    }
}

impl std::fmt::Display for ChartError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotAChart(id) => write!(f, "object {id} is not a chart"),
            Self::ShortSettings => write!(f, "chart settings block too short or not as expected"),
            Self::UnsupportedSource(s) => write!(f, "chart source {s:?} not supported"),
            Self::Script(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for ChartError {}

fn sub_key(sub: u16) -> [u8; 2] {
    sub.to_be_bytes()
}

fn node(layout: u32, object: u32) -> Result<FullKey, ChartError> {
    let o = key_number(object).ok_or(TableError::NoId)?;
    Ok(join(&layouts::entry_path(layout)?, &[&[PER_OBJECT], &o]))
}

/// A calculation at `at/05/{05,06}`, else the pre-v1.1 `at/{05,06}`.
fn calc_at(m: &Items, at: &[Key]) -> Option<Calc> {
    let direct = |at: &[Key]| {
        Some(Calc {
            source: get(m, join(at, &[&[0x05]]))?.clone(),
            exec: get(m, join(at, &[&[0x06]])).cloned().unwrap_or_default(),
        })
    };
    direct(&join(at, &[&[0x05]])).or_else(|| direct(at))
}

fn settings_at(m: &Items, at: &[Key]) -> Option<Settings> {
    if let Some(v) = get(m, at.to_vec()) {
        return Some(Settings {
            bytes: v.clone(),
            len_width: 0,
            pieces: vec![],
        });
    }
    let head = get(m, join(at, &[&[0]]))?;
    let total = head.iter().fold(0usize, |a, &b| a << 8 | usize::from(b));
    let (mut bytes, mut pieces) = (vec![], vec![]);
    for n in 1u32.. {
        if bytes.len() >= total {
            break;
        }
        let piece = get(m, join(at, &[&key_number(n)?]))?;
        if piece.is_empty() {
            return None;
        }
        pieces.push(piece.len());
        bytes.extend_from_slice(piece);
    }
    (bytes.len() == total).then_some(Settings {
        bytes,
        len_width: head.len(),
        pieces,
    })
}

/// Markers for every node above `full`, then the value.
fn put(m: &mut Items, full: FullKey, v: Vec<u8>) {
    for i in 1..full.len() {
        let n = full[..i].to_vec();
        if !m.contains_key(&ItemKey::value(n.clone())) {
            m.entry(ItemKey::marker(n)).or_default();
        }
    }
    m.insert(ItemKey::value(full), v);
}

fn write_settings(m: &mut Items, at: &[Key], s: &Settings) -> Result<(), ChartError> {
    remove_under(m, at);
    if s.len_width == 0 {
        put(m, at.to_vec(), s.bytes.clone());
        return Ok(());
    }
    let len = s.bytes.len().to_be_bytes();
    let head = len
        .get(len.len().saturating_sub(s.len_width)..)
        .ok_or(ChartError::ShortSettings)?;
    put(m, join(at, &[&[0]]), head.to_vec());
    // The template's cut when it adds up, else 1 000-byte parts.
    let sizes = match s.pieces.iter().sum::<usize>() == s.bytes.len() {
        true => s.pieces.clone(),
        false => s.bytes.chunks(PIECE).map(<[u8]>::len).collect(),
    };
    let mut rest = s.bytes.as_slice();
    for (n, size) in (1u32..).zip(sizes) {
        let (piece, r) = rest.split_at(size);
        let k = key_number(n).ok_or(TableError::NoId)?;
        put(m, join(at, &[&k]), piece.to_vec());
        rest = r;
    }
    Ok(())
}

/// v1.1: the calculation in `at/05`, nothing directly under `at`.
fn put_calc(m: &mut Items, at: &[Key], c: Option<&Calc>) {
    let inner = join(at, &[&[0x05]]);
    let k04 = get(m, join(&inner, &[&[0x04]]))
        .or_else(|| get(m, join(at, &[&[0x04]])))
        .cloned();
    remove_under(m, at);
    if let Some(c) = c {
        put(m, join(&inner, &[&[0x04]]), k04.unwrap_or(vec![0x01, 0x00]));
        put(m, join(&inner, &[&[0x05]]), c.source.clone());
        put(m, join(&inner, &[&[0x06]]), c.exec.clone());
    }
}

fn chart_of(m: &Items, layout: u32, object: Object) -> Result<Chart, ChartError> {
    if object.typed() != Some(Typed::Chart) {
        return Err(ChartError::NotAChart(object.id));
    }
    let on = node(layout, object.id)?;
    // Every 2-byte child of the node is a calculation sub-node (§2.4).
    let subs: std::collections::BTreeSet<u16> = m
        .keys()
        .filter(|k| k.full.len() > on.len() && k.full.starts_with(&on))
        .filter_map(|k| <[u8; 2]>::try_from(k.full[on.len()].as_slice()).ok())
        .map(u16::from_be_bytes)
        .collect();
    let calcs: Vec<_> = subs
        .into_iter()
        .filter_map(|s| Some((s, calc_at(m, &join(&on, &[&sub_key(s)]))?)))
        .collect();
    let settings = settings_at(m, &join(&on, &SETTINGS));
    let sort_index = get(m, join(&on, &SORT_INDEX)).cloned();
    Ok(Chart {
        object,
        calcs,
        settings,
        sort_index,
    })
}

/// The items of layout `layout` only, and its objects: every layout with a
/// chart is read this way when a file is opened.
fn layout_of(file: &[u8], layout: u32) -> Result<(Items, Vec<Object>), ChartError> {
    let e = layouts::entry_path(layout)?;
    let m = crate::tables::items_under(file, &e).map_err(TableError::from)?;
    let objects = layouts::objects_of(&m, &e)?.objects;
    Ok((m, objects))
}

/// Every chart of layout `layout`, in stored order.
pub fn read_charts(file: &[u8], layout: u32) -> Result<Vec<Chart>, ChartError> {
    let (m, objects) = layout_of(file, layout)?;
    objects
        .into_iter()
        .filter(|o| o.typed() == Some(Typed::Chart))
        .map(|o| chart_of(&m, layout, o))
        .collect()
}

/// Chart `object` of layout `layout`.
pub fn read_chart(file: &[u8], layout: u32, object: u32) -> Result<Chart, ChartError> {
    let (m, objects) = layout_of(file, layout)?;
    let o = objects
        .into_iter()
        .find(|o| o.id == object)
        .ok_or(ChartError::NotAChart(object))?;
    chart_of(&m, layout, o)
}

/// A chart record (§2.3): kind 13, flags `30400000`, bounds, field 11 =
/// `{1: CHRT, 2: 0, 3: 19}`; no style field (🔸, as the web viewer).
pub fn chart_record(b: Bounds) -> Block {
    let f = |v: f64| Value::Float(v);
    let bounds = Block(vec![
        (1, f(b.top)),
        (2, f(b.left)),
        (3, f(b.bottom)),
        (4, f(b.right)),
    ]);
    let typed = Block(vec![
        (1, Value::Int(CHRT)),
        (2, Value::Int(0)),
        (3, Value::Int(CHART_FIELD3)),
    ]);
    Block(vec![
        (1, Value::Int(OBJ_WEB_VIEWER)),
        (2, Value::Int(0)),
        (3, Value::Int(OBJ_FLAGS)),
        (4, Value::Bytes(bounds.encode())),
        (11, Value::Bytes(typed.encode())),
    ])
}

/// Changes chart `object`'s calculations and settings; `None` removes
/// that sub-node. Everything else in the node is kept.
#[allow(clippy::too_many_arguments)]
pub fn update_chart(
    file: &mut Vec<u8>,
    layout: u32,
    object: u32,
    calcs: &[(u16, Option<Calc>)],
    settings: Option<&Settings>,
    who: Author<'_>,
    storage: Storage,
) -> Result<(), ChartError> {
    read_chart(file, layout, object)?;
    let before = items(file).map_err(TableError::from)?;
    let mut m = before.clone();
    let on = node(layout, object)?;
    for (sub, c) in calcs {
        put_calc(&mut m, &join(&on, &[&sub_key(*sub)]), c.as_ref());
    }
    if let Some(s) = settings {
        write_settings(&mut m, &join(&on, &SETTINGS), s)?;
        // A related part that cannot be read keeps its key.
        if let Some(sort) = s.related_sort() {
            let at = join(&on, &SORT_INDEX);
            let key = sort_index_key(&sort).ok_or(ChartError::ShortSettings)?;
            if !key.is_empty() || get(&m, at.clone()).is_some() {
                put(&mut m, at, key);
            }
        }
    }
    crate::tables::touch(&mut m, &layouts::entry_path(layout)?, who).map_err(TableError::from)?;
    commit(file, &before, &m, storage).map_err(TableError::from)?;
    Ok(())
}

/// v1.3 §2.4: the value of key `8B/0000` for a related sort: the first
/// criterion's field reference (`lp` occurrence, `lp` field) then
/// `00 01` (🔸 meaning); empty when unsorted.
pub fn sort_index_key(sort: &[SortEntry]) -> Option<Vec<u8>> {
    let Some(e) = sort.first() else {
        return Some(vec![]);
    };
    Some([lp(e.occ)?, lp(e.field)?, vec![0x00, 0x01]].concat())
}

/// Inserts a chart whose top-left is `at`, 400 × 200 (§2.1), with
/// `template`'s settings block, or without one CHT-02's default block
/// with [`ChartTheme::basecraft_default`], and bytes 11 / 120 (and 448)
/// from `def`.
#[allow(clippy::too_many_arguments)]
pub fn add_chart(
    file: &mut Vec<u8>,
    layout: u32,
    at: (f64, f64),
    template: Option<&Settings>,
    def: &ChartDef,
    place: Place,
    who: Author<'_>,
    storage: Storage,
) -> Result<u32, ChartError> {
    let mut s = match template {
        Some(t) => t.clone(),
        None => Settings::default_block(&ChartTheme::basecraft_default()),
    };
    s.set_kind(def.kind)?;
    s.set_source(def.source)?;
    let b = Bounds {
        top: at.0,
        left: at.1,
        bottom: at.0 + DEFAULT_HEIGHT,
        right: at.1 + DEFAULT_WIDTH,
    };
    // ponytail: two commits (object, then its node); one pass if
    // add_object ever takes extra node values.
    let id = layouts::add_object(
        file,
        layout,
        NewObject::from(chart_record(b)),
        place,
        who,
        storage,
    )?;
    let calcs: Vec<_> = def
        .calcs
        .iter()
        .map(|(k, c)| (*k, Some(c.clone())))
        .collect();
    update_chart(file, layout, id, &calcs, Some(&s), who, storage)?;
    Ok(id)
}

/// CHT-02 §2.3: adds Y series *n + 1* at the end of chart `object`'s list
/// ([`insert_series`] after the last); returns its number.
#[allow(clippy::too_many_arguments)]
pub fn add_series(
    file: &mut Vec<u8>,
    layout: u32,
    object: u32,
    data: Calc,
    name: Option<Calc>,
    who: Author<'_>,
    storage: Storage,
) -> Result<u16, ChartError> {
    let after = read_chart(file, layout, object)?.series_count();
    let s = SeriesCalcs {
        data: Some(data),
        name,
        ..SeriesCalcs::default()
    };
    insert_series(file, layout, object, after, s, who, storage)
}

/// v1.1 §2.4, the **+** button: inserts `new` after the series at list
/// position `after` (0 = first), grows the block (CHT-02 §2.3) and
/// renumbers every series sub-node from the final list; returns the new
/// series' position.
#[allow(clippy::too_many_arguments)]
pub fn insert_series(
    file: &mut Vec<u8>,
    layout: u32,
    object: u32,
    after: u16,
    new: SeriesCalcs,
    who: Author<'_>,
    storage: Storage,
) -> Result<u16, ChartError> {
    let ch = read_chart(file, layout, object)?;
    let mut list = ch.series_list();
    let p = after.min(u16::try_from(list.len()).unwrap_or(u16::MAX));
    list.insert(usize::from(p), new);
    rewrite_series(file, layout, object, &ch, &list, who, storage)?;
    Ok(p + 1)
}

/// Removes chart `object`'s last Y series (block bytes, byte 299, its
/// sub-nodes, the others renumbered); returns its number. Series 1 is
/// never removed.
pub fn remove_series(
    file: &mut Vec<u8>,
    layout: u32,
    object: u32,
    who: Author<'_>,
    storage: Storage,
) -> Result<u16, ChartError> {
    let ch = read_chart(file, layout, object)?;
    let mut list = ch.series_list();
    list.pop();
    rewrite_series(file, layout, object, &ch, &list, who, storage)?;
    Ok(ch.series_count())
}

/// Replaces `ch`'s series sub-nodes (as numbered by its current list)
/// and its block with `list`'s ([`Chart::set_series`]).
#[allow(clippy::too_many_arguments)]
fn rewrite_series(
    file: &mut Vec<u8>,
    layout: u32,
    object: u32,
    ch: &Chart,
    list: &[SeriesCalcs],
    who: Author<'_>,
    storage: Storage,
) -> Result<(), ChartError> {
    let mut c = ch.clone();
    c.set_series(list)?;
    // Each slot emptied before another calculation takes it.
    let old = ch.calcs.iter().filter(|x| c.calc(x.0) != Some(&x.1));
    let new = c.calcs.iter().filter(|x| ch.calc(x.0) != Some(&x.1));
    let old = old.map(|x| (x.0, None));
    let new = new.map(|x| (x.0, Some(x.1.clone())));
    let calcs: Vec<_> = old.chain(new).collect();
    let s = c.settings.as_ref();
    update_chart(file, layout, object, &calcs, s, who, storage)
}

/// What a chart's calculation gives: its text, or a caller's own type
/// keeping the value too (a time's seconds are not in its digits).
pub trait Datum: Default {
    /// Delimited data: one per line, none when empty.
    fn lines(self) -> Vec<Self>;
}

impl Datum for String {
    fn lines(self) -> Vec<Self> {
        match self.is_empty() {
            true => vec![],
            false => self.split(['\r', '\n']).map(str::to_owned).collect(),
        }
    }
}

/// One Y series of [`Series`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct YSeries<T = String> {
    pub name: Option<T>,
    pub values: Vec<T>,
    /// The series' own X data (*Bulles*, *Nuage de points*, CHT-D1 R10),
    /// radius and labels (*Bulles*, v1.1 §2.4); empty for the other types
    /// and without a calculation.
    pub x: Vec<T>,
    pub radius: Vec<T>,
    pub labels: Vec<T>,
}

/// The data a chart shows (§2.1): one category per column, and one value
/// per column for each Y series.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Series<T = String> {
    pub categories: Vec<T>,
    pub ys: Vec<YSeries<T>>,
}

/// The series of `chart` over `records` (the found set, in order) with
/// `current` the current record's index; `eval` evaluates a calculation
/// on one record. Found set: X and each Y per record. Current record: X
/// and each Y once, split at returns. Y series 1 … *n*
/// ([`Chart::series_count`]).
pub fn series<R>(
    chart: &Chart,
    records: &[R],
    current: Option<usize>,
    eval: impl FnMut(&Calc, &R) -> String,
) -> Result<Series, ChartError> {
    let none = |_: u32, _: &R| None;
    series_related(
        chart,
        records,
        current,
        none,
        |_, _, _| Ordering::Equal,
        eval,
    )
}

/// [`series`], with the related source too (v1.2 §2.4): `related(occ,
/// current)` gives the related records of occurrence `occ` (`None`:
/// unsupported), sorted here by the block's sort, `cmp(criterion, a, b)`
/// comparing two of them ascending on that criterion's field (stable).
/// One category per related record, as the found set; no table chosen or
/// no current record gives no category; names are evaluated on the
/// current record.
pub fn series_related<R, T: Datum>(
    chart: &Chart,
    records: &[R],
    current: Option<usize>,
    mut related: impl FnMut(u32, &R) -> Option<Vec<R>>,
    mut cmp: impl FnMut(&SortEntry, &R, &R) -> Ordering,
    eval: impl FnMut(&Calc, &R) -> T,
) -> Result<Series<T>, ChartError> {
    let source = chart
        .settings
        .as_ref()
        .and_then(Settings::source)
        .ok_or(ChartError::ShortSettings)?;
    let cur = current.and_then(|i| records.get(i));
    let rel: Vec<R>;
    let each: Option<Vec<&R>> = match source {
        Source::FoundSet => Some(records.iter().collect()),
        Source::CurrentRecord => None,
        Source::Related => {
            let s = chart.settings.as_ref().ok_or(ChartError::ShortSettings)?;
            let unsupported = ChartError::UnsupportedSource(source);
            let sort = s.related_sort().ok_or(unsupported.clone())?;
            rel = match (s.related_table(), cur) {
                (Some(o), Some(c)) => related(o, c).ok_or(unsupported)?,
                _ => vec![],
            };
            let mut v: Vec<&R> = rel.iter().collect();
            v.sort_by(|a, b| {
                in_order(
                    &sort,
                    |e, flip| if flip { cmp(e, b, a) } else { cmp(e, a, b) },
                )
            });
            Some(v)
        }
        s => return Err(ChartError::UnsupportedSource(s)),
    };
    Ok(series_over(chart, each, cur, eval))
}

/// How two records compare in a chart's own `sort`: `cmp(criterion, flip)`
/// compares them ascending on its field, the other way round with `flip`.
pub fn in_order(sort: &[SortEntry], mut cmp: impl FnMut(&SortEntry, bool) -> Ordering) -> Ordering {
    sort.iter()
        .map(|e| cmp(e, e.direction == DESCENDING))
        .find(|o| o.is_ne())
        .unwrap_or(Ordering::Equal)
}

/// The series of `chart` with a point for each of `each`, or without, for
/// each line of what `cur` gives; the names are evaluated on `cur`.
pub fn series_over<R, T: Datum>(
    chart: &Chart,
    each: Option<Vec<&R>>,
    cur: Option<&R>,
    mut eval: impl FnMut(&Calc, &R) -> T,
) -> Series<T> {
    let mut ev = |c: Option<&Calc>, r: Option<&R>| match (c, r) {
        (Some(c), Some(r)) => eval(c, r),
        _ => T::default(),
    };
    let mut column = |c: Option<&Calc>| match &each {
        Some(rs) => rs.iter().map(|r| ev(c, Some(r))).collect(),
        None => ev(c, cur).lines(),
    };
    let kind = chart.settings.as_ref().and_then(Settings::kind);
    let bubble = kind == Some(ChartKind::Bubble);
    // CHT-D1 R10.
    let own_x = bubble || kind == Some(ChartKind::Scatter);
    let categories = column(chart.calc(X_DATA));
    // Placed by the block's own list counts, which can differ (CHT-02 §2.8).
    let list = chart.series_list();
    let mut ys: Vec<YSeries<T>> = list
        .iter()
        .map(|s| {
            let values = column(s.data.as_ref());
            let mut own = |c: &Option<Calc>, on: bool| match c.as_ref().filter(|_| on) {
                None => vec![],
                c => column(c),
            };
            YSeries {
                name: None,
                values,
                x: own(&s.x, own_x),
                radius: own(&s.radius, bubble),
                labels: own(&s.labels, bubble),
            }
        })
        .collect();
    for (y, s) in ys.iter_mut().zip(&list) {
        y.name = cur.zip(s.name.as_ref()).map(|(r, c)| ev(Some(c), Some(r)));
    }
    Series { categories, ys }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nested_calc_and_single_value_block() {
        let at: FullKey = vec![vec![0, 0]];
        let mut m = Items::new();
        put(
            &mut m,
            join(&at, &[&[0x05], &[0x05]]),
            vec![0x13, 0x00, 0x00],
        );
        let c = calc_at(&m, &at).map(|c| c.source);
        assert_eq!(c, Some(vec![0x13, 0x00, 0x00]));
        let s: FullKey = vec![vec![0x8B]];
        put(&mut m, s.clone(), vec![7; 20]);
        let got = settings_at(&m, &s).map(|s| (s.bytes.len(), s.len_width));
        assert_eq!(got, Some((20, 0)));
    }
}
