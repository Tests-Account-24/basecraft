//! CHT-01 v1.0: charts, their definition and storage.
//!
//! - A chart is a kind-13 object (as the web viewer) whose field 11.1 is
//!   `CHRT` ([`CHRT`]); [`Object::type_code`] / [`Object::typed`] tell
//!   the two apart.
//! - Its calculations are the sub-nodes `0000`–`0006` of the object's node
//!   `05/<object>` ([`TITLE`] … [`SERIES_NAME`]), each in the CAL-42a form
//!   (keys `04`, `05`, `06`); an empty one has no sub-node.
//! - Its settings block is `8B/000A`: key `00` = the length, keys `01`,
//!   `02`, … the parts ([`Settings`]); only byte 11 (the type), byte 120
//!   (the source) and byte 448 (point types) are written.
//! - [`add_chart`] copies a template's settings block; without one it
//!   fails ([`ChartError::NoTemplate`]): the spec gives no default block.
//! - [`series`]: categories and values from records, through a caller's
//!   evaluator. No drawing (CHT-02).
//!
//! Choices, each 🔸 or silent in the spec:
//! - a calculation is read from `<sub>/{04,05,06}` (the table's wording)
//!   or, failing that, `<sub>/05/{04,05,06}` (the web viewer's form,
//!   LAY-02 §2.8); it is written in the first form; key `04` is kept when
//!   present, else written `01 00` as LAY-02's other calculations;
//! - the settings length key keeps the width it was read with (`0456`
//!   was 2 bytes); a copied block keeps the template's piece sizes; a
//!   block read as a single value is written back as one;
//! - byte 872 (« changed with *Bulles* ») has no known values: it is never
//!   written;
//! - the found set gives one category per record (« one column per
//!   record »; the summary-group display is not decoded); the current
//!   record's data is split at returns (CR or LF) and paired by position.

use crate::layouts::{
    self, Block, Bounds, NewObject, OBJ_FLAGS, OBJ_WEB_VIEWER, Object, Place, Value, WEBV,
};
use crate::scripts::{Calc, ScriptError};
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
/// 🔸 not seen (Bubble's second data or another series): kept as found.
pub const SUB_0004: u16 = 0x0004;
pub const Y_DATA: u16 = 0x0005;
pub const SERIES_NAME: u16 = 0x0006;
const CALC_SUBS: [u16; 7] = [
    TITLE,
    X_TITLE,
    Y_TITLE,
    X_DATA,
    SUB_0004,
    Y_DATA,
    SERIES_NAME,
];

const PER_OBJECT: u8 = 0x05;
const SETTINGS: [&[u8]; 2] = [&[0x8B], &[0x00, 0x0A]];
const BYTE_KIND: usize = 11;
const BYTE_SOURCE: usize = 120;
const BYTE_POINTS: usize = 448;
const PIECE: usize = 1000;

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
    /// 3 (🔸 expected): *Enregistrements liés*.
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

    /// Byte 11, and byte 448 = 1 for Scatter and Bubble, 0 otherwise.
    pub fn set_kind(&mut self, k: ChartKind) -> Result<(), ChartError> {
        self.put(BYTE_KIND, k.code())?;
        let points = matches!(k, ChartKind::Scatter | ChartKind::Bubble);
        self.put(BYTE_POINTS, u8::from(points))
    }

    /// Byte 120.
    pub fn set_source(&mut self, s: Source) -> Result<(), ChartError> {
        self.put(BYTE_SOURCE, s.code())
    }

    fn put(&mut self, at: usize, v: u8) -> Result<(), ChartError> {
        *self.bytes.get_mut(at).ok_or(ChartError::ShortSettings)? = v;
        Ok(())
    }
}

/// A chart object (§2.3).
#[derive(Debug, Clone, PartialEq)]
pub struct Chart {
    pub object: Object,
    /// Sub-node number ([`TITLE`] … [`SERIES_NAME`]) → calculation.
    pub calcs: Vec<(u16, Calc)>,
    pub settings: Option<Settings>,
}

impl Chart {
    pub fn calc(&self, sub: u16) -> Option<&Calc> {
        self.calcs.iter().find(|c| c.0 == sub).map(|c| &c.1)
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
    /// No template settings block: CHT-01 gives no default block.
    NoTemplate,
    NotAChart(u32),
    /// The settings block is shorter than a byte to set.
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
            Self::NoTemplate => write!(
                f,
                "a new chart needs a template settings block (CHT-01 gives no default)"
            ),
            Self::NotAChart(id) => write!(f, "object {id} is not a chart"),
            Self::ShortSettings => write!(f, "chart settings block too short"),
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

/// A calculation at `at/{05,06}`, else `at/05/{05,06}` (module notes).
fn calc_at(m: &Items, at: &[Key]) -> Option<Calc> {
    let direct = |at: &[Key]| {
        Some(Calc {
            source: get(m, join(at, &[&[0x05]]))?.clone(),
            exec: get(m, join(at, &[&[0x06]])).cloned().unwrap_or_default(),
        })
    };
    direct(at).or_else(|| direct(&join(at, &[&[0x05]])))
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

fn put_calc(m: &mut Items, at: &[Key], c: Option<&Calc>) {
    let k04 = get(m, join(at, &[&[0x04]])).cloned();
    remove_under(m, at);
    if let Some(c) = c {
        put(m, join(at, &[&[0x04]]), k04.unwrap_or(vec![0x01, 0x00]));
        put(m, join(at, &[&[0x05]]), c.source.clone());
        put(m, join(at, &[&[0x06]]), c.exec.clone());
    }
}

fn chart_of(m: &Items, layout: u32, object: Object) -> Result<Chart, ChartError> {
    if object.typed() != Some(Typed::Chart) {
        return Err(ChartError::NotAChart(object.id));
    }
    let on = node(layout, object.id)?;
    let calcs = CALC_SUBS
        .iter()
        .filter_map(|&s| Some((s, calc_at(m, &join(&on, &[&sub_key(s)]))?)))
        .collect();
    let settings = settings_at(m, &join(&on, &SETTINGS));
    Ok(Chart {
        object,
        calcs,
        settings,
    })
}

/// Every chart of layout `layout`, in stored order.
pub fn read_charts(file: &[u8], layout: u32) -> Result<Vec<Chart>, ChartError> {
    let m = items(file).map_err(TableError::from)?;
    let objs = layouts::read_objects(file, layout)?;
    objs.objects
        .into_iter()
        .filter(|o| o.typed() == Some(Typed::Chart))
        .map(|o| chart_of(&m, layout, o))
        .collect()
}

/// Chart `object` of layout `layout`.
pub fn read_chart(file: &[u8], layout: u32, object: u32) -> Result<Chart, ChartError> {
    let m = items(file).map_err(TableError::from)?;
    let o = layouts::read_objects(file, layout)?
        .objects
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
    }
    crate::tables::touch(&mut m, &layouts::entry_path(layout)?, who).map_err(TableError::from)?;
    commit(file, &before, &m, storage).map_err(TableError::from)?;
    Ok(())
}

/// Inserts a chart whose top-left is `at`, 400 × 200 (§2.1), with
/// `template`'s settings block and bytes 11 / 120 (and 448) from `def`.
/// Without a template: [`ChartError::NoTemplate`], nothing written.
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
    let mut s = template.ok_or(ChartError::NoTemplate)?.clone();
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

/// The data a chart shows (§2.1): one category and one value per column.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Series {
    pub name: Option<String>,
    pub categories: Vec<String>,
    pub values: Vec<String>,
}

/// The series of `chart` over `records` (the found set, in order) with
/// `current` the current record's index; `eval` evaluates a calculation
/// on one record. Found set: X and Y per record. Current record: X and Y
/// once, split at returns.
pub fn series<R>(
    chart: &Chart,
    records: &[R],
    current: Option<usize>,
    mut eval: impl FnMut(&Calc, &R) -> String,
) -> Result<Series, ChartError> {
    let source = chart
        .settings
        .as_ref()
        .and_then(Settings::source)
        .ok_or(ChartError::ShortSettings)?;
    let cur = current.and_then(|i| records.get(i));
    let mut ev = |sub: u16, r: Option<&R>| match (chart.calc(sub), r) {
        (Some(c), Some(r)) => eval(c, r),
        _ => String::new(),
    };
    let name = cur
        .filter(|_| chart.calc(SERIES_NAME).is_some())
        .map(|r| ev(SERIES_NAME, Some(r)));
    let (categories, values) = match source {
        Source::FoundSet => records
            .iter()
            .map(|r| (ev(X_DATA, Some(r)), ev(Y_DATA, Some(r))))
            .unzip(),
        Source::CurrentRecord => {
            let split = |s: String| -> Vec<String> {
                match s.is_empty() {
                    true => vec![],
                    false => s.split(['\r', '\n']).map(str::to_owned).collect(),
                }
            };
            (split(ev(X_DATA, cur)), split(ev(Y_DATA, cur)))
        }
        s => return Err(ChartError::UnsupportedSource(s)),
    };
    Ok(Series {
        name,
        categories,
        values,
    })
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
