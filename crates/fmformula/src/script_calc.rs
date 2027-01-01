//! A real [`fmstore::runtime::Calc`]: a step's stored calculation
//! (CAL-42a `05` / `06`) decoded into cal01's expression and evaluated
//! against the live [`Runtime`] (CAL-33, CAL-36).
//!
//! - Names: stored formulas hold ids; [`file_names`] reads them from the
//!   file's occurrences, fields and custom functions into a [`NameTable`].
//!   The context occurrence of a step is the first occurrence (lowest id)
//!   of the front window's table (🔸 the window keeps no occurrence).
//! - Fields: the current record's pending value over its stored one, a
//!   global from `t/08`; an occurrence other than the context follows the
//!   relationship graph ([`fmstore::relations::resolve`]) to its first
//!   related record. Number fields read as numbers, others as text.
//! - Variables: `$` / `$$` through [`Runtime::variable`] and
//!   [`Runtime::set_variable`], so a `$` set by cal01 writes through.
//!   🔸 The stored forms hold neither `Let ( $x = … )` nor `$v[n]`
//!   (« unsupported » in [`crate::exec_tokens`]), so no step formula
//!   reaches that path yet.
//! - `Get`: script values from the runtime; `FoundCount`, `RecordNumber`,
//!   `RecordID`, `SortState` and `WindowMode` from the front window's found
//!   set (SCR-15); `TotalRecordCount` over the whole table.
//!   `LayoutName`, `LayoutNumber`, `LayoutTableName` and `LayoutCount`
//!   come from the layout catalog (LAY-01) through the front window's
//!   layout (Go to Layout); without one (no catalog `04`, or no Go to
//!   Layout yet) they fall back to the context occurrence's name and 1
//!   (🔸 a default layout); `WindowName` is the front window's name (SCR-16),
//!   [`ScriptCalc::window_name`] for a window without one;
//!   `LastMessageChoice` from the last Show Custom Dialog (SCR-21).
//!   `TriggerKeystroke` from the running keystroke trigger (SCR-04).
//!   SCR-11: `ActiveFieldName`, `ActiveRepetitionNumber`,
//!   `ActivePortalRowNumber` and `ActiveLayoutObjectName` from the front
//!   window's [`fmstore::runtime::Active`]; SCR-12: `ActiveSelectionStart`
//!   and `ActiveSelectionSize` from its selection. CAL-34: also
//!   `ActiveFieldContents`, `ActiveFieldTableName` and `ActiveRecordNumber`
//!   (`RecordNumber`); with no script running (the Data Viewer) the field
//!   values are empty and the numbers 0. The context occurrence is the
//!   front window's layout's when it has one.
//!
//! - SCR-16, CAL-31, CAL-35, CAL-39: the window's position, size, zoom,
//!   view and the text ruler from the runtime; CAL-32: the front window's
//!   style, UUID, visibility, bars, menu set and content area from its
//!   [`fmstore::windows::Chrome`], `LayoutAccess` 2 (full access, 🔸
//!   privileges not modelled), `WindowOrientation` (-1) and `PageCount`
//!   (empty) cal01's defaults, `PrinterName` and `WindowDesktop*` from
//!   [`ScriptCalc::system`] (else empty); `FileName`, `FilePath`
//!   (`file:/C:/…`) and `FileSize` from [`Runtime::path`] and the file;
//!   the clock from [`ScriptCalc::clock`] (read at each call); the
//!   machine's values (folders, versions, screen, host name …) from
//!   [`ScriptCalc::system`], else cal01's neutral defaults.
//! - CAL-21: `GetRecordIDsFromFoundSet` reads the front window's found
//!   set; `GetLayoutObjectAttribute` its layout, objects typed from their
//!   LAY-02 kind (`field`, `text`, `line`, `rectangle`, `portal`,
//!   `button`; v1.3 §2.8, 🔸 names not in CAL-21: `tab control`, `tab
//!   panel`, `slide control`, `slide panel`, `popover button`, `popover`,
//!   `button bar`, `web viewer`; a segment is a `button`; v1.4 §2.9
//!   observed all but the two controls). §2.8: a
//!   container's field-6 objects are its children, with absolute bounds
//!   ([`fmstore::layouts::LayoutObjects::absolute_bounds`]), for
//!   `enclosingObject` / `containedObjects`; v1.4 §2.9: a popover is its
//!   button's child (17.3), panels, popover buttons, popovers and button
//!   bars are containers even when empty, names are the file's (key `10`)
//!   unless [`Runtime::object_names`] overrides them, and
//!   `isFrontTabPanel` / `isFrontPanel` follow
//!   [`fmstore::layouts::LayoutObjects::is_front`]. Paths follow Windows (cal01's default). LAY-03: an
//!   object's format from [`Runtime::object_formats`], else its stored
//!   key `0D` ([`fmstore::layouts::decode_format`]), `content` from the
//!   field's stored text.
//! - CAL-20: [`cal01::Design`] over the file's catalogs (tables, fields,
//!   occurrences, relationships, layouts with their objects and
//!   [`Runtime::object_names`], scripts, value lists with their SCH-06
//!   items) and the runtime's windows and open files. Choices (🔸): object
//!   order is the stacking order (back to front); an object inside a
//!   portal is the portal's child (the portal whose first object it is,
//!   else the first portal); rotation in degrees from style entry 613
//!   (LAY-06 v1.7), repetitions shown vertically;
//!   `FieldStyle` `Standard` for an edit box, empty for other controls;
//!   an external occurrence has no fields; `BaseTableComment` is empty.
//!
//! - LAY-05: `isObjectHidden` evaluates the object's hide calculation
//!   (`8D`) on the current record, [`ScriptCalc::object_hidden`] likewise;
//!   [`ScriptCalc::object_style`] gives the conditional formatting's
//!   [`CondStyle`] (true conditions in list order, the later one winning
//!   per property); `Self` is the object's field, typed (dates and times
//!   included). A « La valeur » condition stores its operand (`05`) and
//!   operator (effects field 3): `Self` is compared with the operand
//!   (3–8), `PatternCount` (9, 10), `Left` / `Right` (11, 12); v1.1: 1
//!   (between `05` and the month/day/year value of `06`, bounds included
//!   🔸); v1.2: 2 (the negation of 1); v1.4: 13–20 store their whole test
//!   in `05` (`IsEmpty ( Self )`, `GetAsDate ( Self ) < Get ( CurrentDate
//!   )`…, [`operator_source`]), evaluated as a formula. A condition
//!   whose checkbox is off (mask bit 1 clear, v1.2) or without its
//!   calculation `05` (pasted as XML, v1.3) applies nothing. [`value_condition`], [`between_condition`],
//!   [`formula_condition`], [`operand_source`] and [`stored_value`] build
//!   conditions. A failed evaluation hides nothing and applies nothing
//!   (🔸).
//! - LAY-06: `GetLayoutObjectAttribute`'s bounds have the anchors applied
//!   ([`fmstore::layouts::Object::bounds_in`]) for the front window's
//!   display area ([`fmstore::layouts::display_area`]) over the layout's
//!   width (1024 when unset) and height.
//! - LAY-09: `content` of a text object and [`ScriptCalc::object_text`]
//!   merge its stored text: a merge field is the value (related record
//!   included), unknown occurrence kept as stored; `$`/`$$` variables;
//!   `{{1015}}` `?`, `{{1020}}` `Get ( RecordNumber )`, `{{1002}}` /
//!   `{{1029}}` today / now from the clock at each read (CAL-35 text in
//!   the locale); anything else as stored. Values are the stored text
//!   (🔸 no LAY-03 format).
//! - NET-05: a web viewer's `source` is
//!   [`Runtime::web_viewer_source`], its `content`
//!   [`Runtime::web_content`] (passed in the object's `text` / `style`).
//!
//! The schema is read once per [`ScriptCalc`] (scripts do not change it)
//! and each decoded formula is cached, so deep call chains do not rescan
//! the file.

use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

use cal01::design::{self, BaseTable, Design, LayoutObject};
use cal01::{BinOp, Cmp, Context, CustomFunction, Expr, LocaleElements, SqlTable, UnOp, Value};
use fmstore::fields::{DataType, read_fields};
use fmstore::index::Lang;
use fmstore::layouts::{
    CondStyle, Condition, DEFAULT_WIDTH, DISPLAY_EDIT, Effects, LayoutObjects, OBJ_BUTTON,
    OBJ_BUTTON_BAR, OBJ_FIELD, OBJ_LINE, OBJ_POPOVER, OBJ_POPOVER_BUTTON, OBJ_PORTAL,
    OBJ_RECTANGLE, OBJ_SLIDE_CONTROL, OBJ_SLIDE_PANEL, OBJ_TAB_CONTROL, OBJ_TAB_PANEL, OBJ_TEXT,
    OBJ_WEB_VIEWER, OP_BETWEEN, OP_LESS_DAYS_BEFORE, OP_MORE_DAYS_AFTER, OP_NOT_BETWEEN,
    decode_format, display_area, read_layout_list, read_layouts, read_objects,
};
use fmstore::merge::{self, SYM_DATE, SYM_PAGE, SYM_RECORD, SYM_TIME};
use fmstore::occurrences::{read_occurrences, read_sources};
use fmstore::record::read_record;
use fmstore::records::{mod_count, read_global_rep, record_ids, record_path};
use fmstore::relations::{Op, current_year, read_relationships, resolve, routes, table_data};
use fmstore::runtime::{Calc, Runtime};
use fmstore::scripts;
use fmstore::tables::{TABLES, read_catalog};
use fmstore::valuelists::{RecordId, ValueList, ValueListFile, items_of, read_value_lists};

use crate::token::{Form, decode};
use crate::{Error, FieldRef, NameTable, Names, arity_hints, let_names, parse_exec, to_expr};

/// The file's names, every local occurrence's fields under it, and the
/// custom functions; context unset (0).
pub fn file_names(file: &[u8]) -> Result<NameTable, Error> {
    Ok(Schema::read(file)?.names)
}

/// A field's type and whether it is global.
type FieldKind = (Option<DataType>, bool);

/// What decoding and field reads need of the schema.
struct Schema {
    names: NameTable,
    /// occurrence → base table (local occurrences only).
    tables: BTreeMap<u32, u32>,
    /// (table, field) → kind.
    kinds: HashMap<(u32, u32), FieldKind>,
    functions: BTreeMap<u32, fmstore::customfunctions::CustomFunction>,
    /// layout → its occurrence (layouts proper only), for the context.
    layouts: BTreeMap<u32, u32>,
}

fn store(e: impl std::fmt::Debug) -> Error {
    Error::Store(format!("{e:?}"))
}

impl Schema {
    fn read(file: &[u8]) -> Result<Self, Error> {
        let mut s = Schema {
            names: NameTable::default(),
            tables: BTreeMap::new(),
            kinds: HashMap::new(),
            functions: fmstore::customfunctions::read_custom_functions(file).map_err(store)?,
            layouts: read_layouts(file)
                .unwrap_or_default()
                .into_iter()
                .filter(|(_, l)| l.kind() == fmstore::layouts::Kind::Layout)
                .filter_map(|(id, l)| Some((id, l.occurrence()?)))
                .collect(),
        };
        let mut catalogs = BTreeMap::new();
        for (id, o) in read_occurrences(file).map_err(store)? {
            s.names.occurrences.push((id, o.name));
            let Some(d) = o.def.filter(|d| d.source == 0) else {
                continue;
            };
            s.tables.insert(id, d.table);
            if let std::collections::btree_map::Entry::Vacant(e) = catalogs.entry(d.table) {
                e.insert(read_fields(file, d.table).map_err(store)?);
            }
            for (&fid, f) in &catalogs[&d.table].fields {
                s.names.fields.push((id, fid, f.name.clone()));
                let kind = f
                    .definition
                    .map_or((None, false), |d| (d.data_type(), d.options().global()));
                s.kinds.insert((d.table, fid), kind);
            }
        }
        s.names.functions = s
            .functions
            .iter()
            .map(|(&id, f)| (id, f.def.name.clone(), f.def.params.len()))
            .collect();
        Ok(s)
    }

    /// The first occurrence of `table`.
    fn context(&self, table: u32) -> u32 {
        self.tables
            .iter()
            .find(|(_, t)| **t == table)
            .map_or(0, |(&o, _)| o)
    }
}

/// Decodes a step calculation: `06` read as a tree (operand counts and
/// Let names from `05` when it decodes), or `05` alone when `06` is empty.
pub fn decode_calc(
    f: &scripts::Calc,
    loc: &'static LocaleElements,
    names: &dyn Names,
) -> Result<Expr, Error> {
    let source = decode(&f.source, Form::Source).unwrap_or_default();
    if f.exec.is_empty() {
        return crate::source_expr(&source, loc, names);
    }
    let node = parse_exec(&f.exec, &arity_hints(&source))?;
    to_expr(&node, names, &let_names(&source))
}

/// The clock (CAL-35): microseconds since 0001-01-01 00:00 UTC and the
/// local offset in seconds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Clock {
    pub utc_us: i128,
    pub offset_secs: i64,
}

/// Microseconds from 0001-01-01 to 1970-01-01 (719 162 days).
pub const UNIX_EPOCH_US: i128 = 719_162 * 86_400 * 1_000_000;

/// The system clock, offset 0 (🔸 no time zone without a crate).
pub fn system_clock() -> Clock {
    let us = fmlocale::unix_now().as_micros() as i128;
    Clock {
        utc_us: UNIX_EPOCH_US + us,
        offset_secs: 0,
    }
}

const DAY_US: i128 = 86_400 * 1_000_000;

impl Clock {
    /// Local time in whole seconds (🔸 truncated), as microseconds.
    fn local_us(&self) -> i128 {
        let l = self.utc_us + i128::from(self.offset_secs) * 1_000_000;
        l - l.rem_euclid(1_000_000)
    }

    /// `Get` of the CAL-35 parameter `p` (lower case), if it is one.
    pub fn get(&self, p: &str) -> Option<Value> {
        let local = self.local_us();
        let tv = |v| Value::Temporal(v);
        Some(match p {
            "currentdate" => tv(cal15::Value::Date {
                serial: i64::try_from(local.div_euclid(DAY_US)).ok()? + 1,
                sep: None,
            }),
            "currenttime" => tv(cal15::Value::Time {
                micros: local.rem_euclid(DAY_US),
                twelve_hour: false,
                hour_only: false,
            }),
            "currenttimestamp" | "currenthosttimestamp" => tv(cal15::Value::Timestamp(local, None)),
            "currenttimeutcmilliseconds" => text(self.utc_us.div_euclid(1000)),
            "currenttimeutcmicroseconds" => text(self.utc_us),
            _ => return None,
        })
    }
}

/// `Get ( FilePath )`: `file:/C:/dir/name.fmp12` (CAL-31 §2.2).
pub fn file_url(path: &std::path::Path) -> String {
    let s = path.to_string_lossy().replace('\\', "/");
    match s.as_str() {
        "" => String::new(),
        _ if s.starts_with('/') => format!("file:{s}"),
        _ => format!("file:/{s}"),
    }
}

/// The runtime's evaluator over cal01 (module notes).
pub struct ScriptCalc {
    pub loc: &'static LocaleElements,
    /// `Get ( WindowName )`: the file name without extension (CAL-33).
    pub window_name: String,
    /// CAL-35: read at each `Get` ([`system_clock`] by default).
    pub clock: Box<dyn Fn() -> Clock>,
    /// CAL-31, CAL-39: the machine's values by `Get` parameter
    /// (`DocumentsPath`, `ApplicationVersion`, …), matched without case.
    pub system: Vec<(String, Value)>,
    schema: Option<Schema>,
    /// (context occurrence, `05`, `06`) → expression.
    cache: HashMap<(u32, Vec<u8>, Vec<u8>), Rc<Expr>>,
}

impl ScriptCalc {
    pub fn new(loc: &'static LocaleElements, window_name: impl Into<String>) -> Self {
        Self {
            loc,
            window_name: window_name.into(),
            clock: Box::new(system_clock),
            system: Vec::new(),
            schema: None,
            cache: HashMap::new(),
        }
    }
}

/// A cal01 code as a step error: a code beyond 16 bits (cal01's
/// whole-expression failures) is 1200, FileMaker's generic calculation
/// error (🔸).
fn step_code(c: u32) -> u16 {
    u16::try_from(c).unwrap_or(1200)
}

impl Calc for ScriptCalc {
    fn eval(&mut self, f: &scripts::Calc, rt: &mut Runtime) -> Result<Value, u16> {
        let (ctx, expr) = self.decoded(f, rt)?;
        self.run(&expr, ctx, rt, None)
    }

    fn text(&self, v: &Value) -> String {
        v.to_text(self.loc)
    }

    /// CAL-02 §2.8: a non-zero number; an error value (`?`) is true, as in
    /// an If test (CAL-04 §2.2).
    fn truth(&self, v: &Value) -> bool {
        let l = self.l02();
        match v {
            Value::Invalid { temporal, .. } => !temporal,
            Value::Number(n) => n.as_ref().is_some_and(|n| !n.visible().is_zero()),
            v => cal02::Value::Text(v.to_text(self.loc))
                .to_boolean(&l)
                .unwrap_or(true),
        }
    }
}

impl ScriptCalc {
    fn l02(&self) -> cal02::Locale {
        cal02::Locale {
            decimal: self.loc.decimal_sep,
            month_first: false,
        }
    }

    /// The context occurrence (the schema read once).
    fn context(&mut self, rt: &Runtime) -> Result<u32, u16> {
        if self.schema.is_none() {
            self.schema = Some(Schema::read(&rt.file).map_err(|_| 1200u16)?);
        }
        let Some(schema) = self.schema.as_ref() else {
            return Err(1200);
        };
        // Runtime::context_occurrence over the cached schema: it rereads
        // the catalogs, which made every evaluation scan the file.
        Ok(rt
            .window()
            .layout
            .and_then(|l| schema.layouts.get(&l).copied())
            .filter(|o| schema.tables.contains_key(o))
            .unwrap_or_else(|| schema.context(rt.window().record.table)))
    }

    /// The context occurrence and `f` decoded (cached).
    fn decoded(&mut self, f: &scripts::Calc, rt: &Runtime) -> Result<(u32, Rc<Expr>), u16> {
        let ctx = self.context(rt)?;
        let Some(schema) = self.schema.as_mut() else {
            return Err(1200);
        };
        let key = (ctx, f.source.clone(), f.exec.clone());
        if let Some(e) = self.cache.get(&key) {
            return Ok((ctx, Rc::clone(e)));
        }
        schema.names.context = ctx;
        let e = decode_calc(f, self.loc, &schema.names).map_err(|e| match e {
            Error::Unresolved(_) => 102u16,
            _ => 1200,
        })?;
        let e = Rc::new(e);
        self.cache.insert(key, Rc::clone(&e));
        Ok((ctx, e))
    }

    /// Evaluates `expr` from occurrence `ctx`, `Self` being field `this`.
    fn run(
        &mut self,
        expr: &Expr,
        ctx: u32,
        rt: &mut Runtime,
        this: Option<FieldRef>,
    ) -> Result<Value, u16> {
        let Some(schema) = self.schema.as_mut() else {
            return Err(1200);
        };
        schema.names.context = ctx;
        let mut live = Live {
            rt,
            schema,
            ctx,
            loc: self.loc,
            window_name: &self.window_name,
            clock: &*self.clock,
            system: &self.system,
            this,
        };
        cal01::eval(expr, self.loc, &mut live)
            .result
            .map_err(step_code)
    }

    /// LAY-05 §2.1: whether object `id` of `layout` is hidden on the
    /// front window's current record (its hide calculation is true).
    pub fn object_hidden(&mut self, rt: &mut Runtime, layout: u32, id: u32) -> bool {
        let Some(c) = layout_object(rt, layout, id).and_then(|o| o.hide) else {
            return false;
        };
        self.eval(&c, rt).is_ok_and(|v| self.truth(&v))
    }

    /// LAY-09 §2.2: the text of object `id` of `layout` as browse mode
    /// shows it on the front window's current record (merge fields,
    /// variables and symbols replaced, [`Design::merge_text`]); `None`
    /// for an object without text. For the UI, which draws it.
    pub fn object_text(&mut self, rt: &mut Runtime, layout: u32, id: u32) -> Option<String> {
        let o = layout_object(rt, layout, id)?;
        let text = o.text.clone()?;
        if !live_text(&o) {
            return Some(text);
        }
        let ctx = self.context(rt).ok()?;
        let schema = self.schema.as_mut()?;
        schema.names.context = ctx;
        let live = Live {
            rt,
            schema,
            ctx,
            loc: self.loc,
            window_name: &self.window_name,
            clock: &*self.clock,
            system: &self.system,
            this: None,
        };
        Some(live.merge_text(&text))
    }

    /// LAY-05 §2.3: what the conditional formatting of object `id` of
    /// `layout` sets on the front window's current record: every true
    /// condition in list order, a later one winning per property. The UI
    /// draws it over the object's own style; the value is unchanged.
    pub fn object_style(&mut self, rt: &mut Runtime, layout: u32, id: u32) -> CondStyle {
        let Some(o) = layout_object(rt, layout, id) else {
            return CondStyle::default();
        };
        let this = o.field.map(|f| FieldRef {
            occurrence: f.field.occurrence,
            field: f.field.field,
        });
        let mut style = CondStyle::default();
        for c in &o.conditions {
            let Some(fx) = Effects::decode(&c.effects) else {
                continue;
            };
            if fx.is_on() && self.condition_true(c, fx.operator, rt, this) {
                style = style.then(fx.style());
            }
        }
        style
    }

    /// A formula (`op` 0) or a value condition (`op` from 1) on `this`.
    fn condition_true(
        &mut self,
        c: &Condition,
        op: u64,
        rt: &mut Runtime,
        this: Option<FieldRef>,
    ) -> bool {
        // v1.3 §2.6: a condition without its calculation (`05`, as pasted
        // in clipboard XML) applies nothing.
        let Some(calc) = &c.calc else {
            return false;
        };
        let Ok((ctx, operand)) = self.decoded(calc, rt).map(|(ctx, e)| (ctx, (*e).clone())) else {
            return false;
        };
        let second = matches!(op, OP_BETWEEN | OP_NOT_BETWEEN)
            .then(|| self.second_operand(&c.second, this))
            .flatten();
        // A formula, and v1.4 operators 13–20, store the whole test.
        let test = if op == 0 || (13..=OP_LESS_DAYS_BEFORE).contains(&op) {
            Some(operand)
        } else {
            value_test(op, operand, second)
        };
        let Some(test) = test else {
            return false;
        };
        self.run(&test, ctx, rt, this).is_ok_and(|v| self.truth(&v))
    }
}

impl ScriptCalc {
    /// v1.1: the second value of « est comprise entre » (key `06`, a
    /// date as month/day/year) as an operand of `this`'s type.
    fn second_operand(&self, text: &str, this: Option<FieldRef>) -> Option<Expr> {
        let schema = self.schema.as_ref()?;
        let this = this?;
        let table = schema.tables.get(&this.occurrence)?;
        let ty = schema.kinds.get(&(*table, this.field))?.0?;
        let src = match (ty, mdy(text)) {
            (DataType::Date, Some((m, d, y))) => format!("Date({m};{d};{y})"),
            _ => operand_source(text, ty, self.loc),
        };
        let c = compiled(&src, self.loc, &schema.names).ok()?;
        decode_calc(&c, self.loc, &schema.names).ok()
    }
}

/// `m/d/y` as numbers.
fn mdy(text: &str) -> Option<(u32, u32, i32)> {
    let mut p = text.split('/').map(str::trim);
    let r = (
        p.next()?.parse().ok()?,
        p.next()?.parse().ok()?,
        p.next()?.parse().ok()?,
    );
    p.next().is_none().then_some(r)
}

/// LAY-02 §2.8: object `id` with its field-6 objects (and v1.4 §2.9 a
/// popover button's popover) nested, at most
/// `depth` levels (a cyclic field 6 stops there).
fn nest(
    objs: &LayoutObjects,
    id: u32,
    view: &dyn Fn(&fmstore::layouts::Object) -> LayoutObject,
    depth: usize,
) -> Option<LayoutObject> {
    let o = objs.get(id)?;
    let mut v = view(o);
    if let Some(d) = depth.checked_sub(1) {
        // v1.4 §2.9: a popover is inside its popover button.
        v.children = o
            .children
            .iter()
            .copied()
            .chain(objs.popover_of(id))
            .filter_map(|c| nest(objs, c, view, d))
            .collect();
    }
    Some(v)
}

/// LAY-09 v1.5 §2.5: whether a text object's placeholders are replaced
/// (bit `08` of 7.1; other objects, or 7.1 not stored: by the text).
fn live_text(o: &fmstore::layouts::Object) -> bool {
    let flags = fmstore::layouts::text_flags(o).filter(|_| o.kind == OBJ_TEXT);
    merge::live(flags, o.text.as_deref().unwrap_or(""))
}

fn layout_object(rt: &Runtime, layout: u32, id: u32) -> Option<fmstore::layouts::Object> {
    read_objects(&rt.file, layout).ok()?.get(id).cloned()
}

/// LAY-05 §2.2: « La valeur » operator `op` (1–12) between `Self` and
/// `x` (and `y` for « est (non) comprise entre », both bounds included
/// 🔸) (module notes). 13–20 store their test ([`operator_source`]).
fn value_test(op: u64, x: Expr, y: Option<Expr>) -> Option<Expr> {
    let s = || Expr::Call("Self", Vec::new());
    let cmp = |c, a: Expr, b: Expr| Expr::Binary(BinOp::Cmp(c), Box::new(a), Box::new(b));
    Some(match op {
        3 => cmp(Cmp::Eq, s(), x),
        4 => cmp(Cmp::Ne, s(), x),
        5 => cmp(Cmp::Gt, s(), x),
        6 => cmp(Cmp::Lt, s(), x),
        7 => cmp(Cmp::Ge, s(), x),
        8 => cmp(Cmp::Le, s(), x),
        9 => Expr::Call("PatternCount", vec![s(), x]),
        10 => Expr::Unary(
            UnOp::Not,
            Box::new(Expr::Call("PatternCount", vec![s(), x])),
        ),
        11 | 12 => {
            let n = Expr::Call("Length", vec![x.clone()]);
            let part = if op == 11 { "Left" } else { "Right" };
            cmp(Cmp::Eq, Expr::Call(part, vec![s(), n]), x)
        }
        OP_BETWEEN => Expr::Binary(
            BinOp::And,
            Box::new(cmp(Cmp::Ge, s(), x)),
            Box::new(cmp(Cmp::Le, s(), y?)),
        ),
        OP_NOT_BETWEEN => Expr::Binary(
            BinOp::Or,
            Box::new(cmp(Cmp::Lt, s(), x)),
            Box::new(cmp(Cmp::Gt, s(), y?)),
        ),
        _ => return None,
    })
}

/// LAY-05 §2.2: the operand formula of « La valeur » `text` on a field
/// of type `ty`, the text read in the file's locale: a date
/// `Date(m;d;y)`, a time `Time(h;m;s)`, a timestamp
/// `Timestamp(Date(…);Time(…))`, a number in the locale's form, else
/// (text, or a value that does not convert) a quoted text.
pub fn operand_source(text: &str, ty: DataType, loc: &'static LocaleElements) -> String {
    let ctx = cal15::Ctx {
        locale: loc,
        current_year: current_year(),
    };
    let date = |serial: i64| {
        let (y, m, d) = cal15::cal::ymd(serial);
        format!("Date({m};{d};{y})")
    };
    let time = |us: i128| {
        let us = us.rem_euclid(86_400_000_000);
        let (h, m, s) = (us / 3_600_000_000, us / 60_000_000 % 60, us % 60_000_000);
        let s = if s % 1_000_000 == 0 {
            (s / 1_000_000).to_string()
        } else {
            let f = format!("{:06}", s % 1_000_000);
            // Compiled in `loc`, as a number value is.
            let dec = loc.decimal_sep;
            format!("{}{dec}{}", s / 1_000_000, f.trim_end_matches('0'))
        };
        format!("Time({h};{m};{s})")
    };
    let day = 86_400_000_000i128;
    let typed = match ty {
        DataType::Date => cal15::text::parse_date(text, &ctx).map(|(s, _)| date(s)),
        DataType::Time => cal15::text::parse_time(text, &ctx).map(|(us, _)| time(us)),
        DataType::Timestamp => cal15::text::parse_timestamp(text, &ctx).and_then(|us| {
            let serial = i64::try_from(us.div_euclid(day)).ok()? + 1;
            Some(format!("Timestamp({};{})", date(serial), time(us)))
        }),
        DataType::Number => {
            let l = cal02::Locale {
                decimal: loc.decimal_sep,
                month_first: false,
            };
            match cal02::text_to_number(text, &l) {
                Ok(Some(n)) => Some(Value::number(n).to_text(loc)),
                _ => None,
            }
        }
        _ => None,
    };
    typed.unwrap_or_else(|| format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\"")))
}

fn compiled(
    src: &str,
    loc: &'static LocaleElements,
    names: &dyn Names,
) -> Result<scripts::Calc, Error> {
    let c = crate::compile(src, loc, names)?;
    Ok(scripts::Calc {
        source: c.source,
        exec: c.exec,
    })
}

/// LAY-05 v1.4: the calculation (`05`) a confirmed condition with value
/// operator 13–20 stores, `days` (17–20) compiled as a number; `None`
/// for other operators (they store their operand).
pub fn operator_source(op: u64, days: &str, loc: &'static LocaleElements) -> Option<String> {
    const SINCE: &str = "( Get ( CurrentDate ) - GetAsDate ( Self ) )";
    const UNTIL: &str = "( GetAsDate ( Self ) - Get ( CurrentDate ) )";
    let x = || operand_source(days, DataType::Number, loc);
    Some(match op {
        13 => "IsEmpty ( Self )".into(),
        14 => "GetAsDate ( Self ) < Get ( CurrentDate )".into(),
        15 => "GetAsDate ( Self ) = Get ( CurrentDate )".into(),
        16 => "GetAsDate ( Self ) > Get ( CurrentDate )".into(),
        17 => format!("{SINCE} > {}", x()),
        18 => format!("{UNTIL} > {}", x()),
        19 => format!("{SINCE} < {}", x()),
        20 => format!("{UNTIL} < {}", x()),
        _ => return None,
    })
}

/// LAY-05: a « La valeur » condition, operator `op` (3–20, §2.2) with
/// the typed `text`: the operand compiled from [`operand_source`], the
/// text kept for `01` (v1.1: a date as month/day/year), `op` in the
/// effects. Operators 13–20 store their whole test in `05`
/// ([`operator_source`]): 13–16 take no value (empty text), 17–20 a day
/// count (`01`; v1.2 §2.5: `06` empty). 1 and 2 go through
/// [`between_condition`].
pub fn value_condition(
    op: u64,
    text: &str,
    ty: DataType,
    style: &CondStyle,
    loc: &'static LocaleElements,
    names: &dyn Names,
) -> Result<Condition, Error> {
    if !(3..=OP_LESS_DAYS_BEFORE).contains(&op) {
        return Err(Error::Unsupported("LAY-05 operator without known storage"));
    }
    let (text, calc) = match operator_source(op, text, loc) {
        Some(src) => (
            if op >= OP_MORE_DAYS_AFTER {
                text.to_string()
            } else {
                String::new()
            },
            compiled(&src, loc, names)?,
        ),
        None => (
            stored_value(text, ty, loc),
            compiled(&operand_source(text, ty, loc), loc, names)?,
        ),
    };
    Ok(Condition {
        text,
        calc: Some(calc),
        effects: Effects::new(style, op).encode(),
        ..Condition::default()
    })
}

/// LAY-05 v1.1: « est comprise entre » `first` and `second` (operator 1,
/// or v1.2 « est non comprise entre », 2, when `not`): `01` and `06` hold
/// the values (a date as month/day/year), `05` the first operand compiled
/// (🔸 its exact form).
pub fn between_condition(
    not: bool,
    first: &str,
    second: &str,
    ty: DataType,
    style: &CondStyle,
    loc: &'static LocaleElements,
    names: &dyn Names,
) -> Result<Condition, Error> {
    Ok(Condition {
        text: stored_value(first, ty, loc),
        second: stored_value(second, ty, loc),
        calc: Some(compiled(&operand_source(first, ty, loc), loc, names)?),
        effects: Effects::new(style, if not { OP_NOT_BETWEEN } else { OP_BETWEEN }).encode(),
    })
}

/// v1.1: a value as stored in `01` / `06`: a date typed in the file's
/// locale becomes `MM/DD/YYYY` (`10/01/2020` -> `01/10/2020`); anything
/// else is kept as typed.
pub fn stored_value(text: &str, ty: DataType, loc: &'static LocaleElements) -> String {
    let ctx = cal15::Ctx {
        locale: loc,
        current_year: current_year(),
    };
    match ty {
        DataType::Date => cal15::text::parse_date(text, &ctx).map_or_else(
            || text.to_string(),
            |(serial, _)| {
                let (y, m, d) = cal15::cal::ymd(serial);
                format!("{m:02}/{d:02}/{y}")
            },
        ),
        _ => text.to_string(),
    }
}

/// [`stored_value`] undone: a date's stored month/day/year in the form of
/// `loc`, as it is typed there; any other text as it is.
pub fn shown_value(text: &str, ty: DataType, loc: &'static LocaleElements) -> String {
    let mut n = text.split('/').map(|p| p.trim().parse::<i64>().ok());
    match (ty, n.next(), n.next(), n.next(), n.next()) {
        (DataType::Date, Some(Some(m)), Some(Some(d)), Some(Some(y)), None) => {
            let serial = cal15::cal::serial(y, m, d);
            if cal15::cal::ymd(serial) != (y, m, d) {
                return text.to_string();
            }
            cal15::text::format_date(serial, None, loc)
        }
        _ => text.to_string(),
    }
}

/// LAY-05: a « La formule est » condition (`Self` is the object's content).
pub fn formula_condition(
    src: &str,
    style: &CondStyle,
    loc: &'static LocaleElements,
    names: &dyn Names,
) -> Result<Condition, Error> {
    Ok(Condition {
        calc: Some(compiled(src, loc, names)?),
        effects: Effects::new(style, 0).encode(),
        ..Condition::default()
    })
}

/// cal01's view of the runtime during one evaluation.
struct Live<'a> {
    rt: &'a mut Runtime,
    schema: &'a Schema,
    ctx: u32,
    loc: &'static LocaleElements,
    window_name: &'a str,
    clock: &'a dyn Fn() -> Clock,
    system: &'a [(String, Value)],
    /// LAY-05: the field `Self` reads.
    this: Option<FieldRef>,
}

fn text(s: impl ToString) -> Value {
    Value::Text(s.to_string())
}

impl Live<'_> {
    /// Stored text as the field's type.
    fn typed(&self, kind: FieldKind, s: String) -> Value {
        if kind.0 == Some(DataType::Number) && !s.is_empty() {
            let l = cal02::Locale {
                decimal: self.loc.decimal_sep,
                month_first: false,
            };
            if let Ok(Some(n)) = cal02::text_to_number(&s, &l) {
                return Value::number(n);
            }
        }
        Value::Text(s)
    }

    /// Stored text as the field's type, dates and times included (CAL-41a).
    fn typed_full(&self, t: Option<DataType>, s: String) -> Value {
        let ctx = cal15::Ctx {
            locale: self.loc,
            current_year: current_year(),
        };
        let temporal = match t {
            Some(DataType::Date) => cal15::text::parse_date(&s, &ctx)
                .map(|(serial, _)| cal15::Value::Date { serial, sep: None }),
            Some(DataType::Time) => {
                cal15::text::parse_time(&s, &ctx).map(|(micros, _)| cal15::Value::Time {
                    micros,
                    twelve_hour: false,
                    hour_only: false,
                })
            }
            Some(DataType::Timestamp) => {
                cal15::text::parse_timestamp(&s, &ctx).map(|us| cal15::Value::Timestamp(us, None))
            }
            _ => return self.typed((t, false), s),
        };
        temporal.map_or(Value::Text(s), Value::Temporal)
    }

    /// Repetition `rep` of field `r` (current record or first related).
    fn value(&self, r: FieldRef, rep: u16) -> Option<String> {
        let table = *self.schema.tables.get(&r.occurrence)?;
        let fid = u16::try_from(r.field).ok()?;
        let global = self
            .schema
            .kinds
            .get(&(table, r.field))
            .is_some_and(|k| k.1);
        if global {
            return read_global_rep(&self.rt.file, table, fid, rep)
                .ok()
                .flatten();
        }
        let b = &self.rt.window().record;
        let current = b.record(&self.rt.file).ok()?;
        if r.occurrence == self.ctx {
            return current.fields.get(&fid)?.get(&rep).cloned();
        }
        let (first, owned) = self.related(self.ctx, r.occurrence)?;
        let rec = &owned
            .records
            .iter()
            .find(|x| Some(&x.0) == first.first())?
            .1;
        rec.fields.get(&fid)?.get(&rep).cloned()
    }

    /// The records of `to` related to the current record of `from` (the
    /// context), with `to`'s table data: the route hop by hop.
    fn related(&self, from: u32, to: u32) -> Option<(Vec<u32>, fmstore::relations::TableData)> {
        let current = self.rt.window().record.record(&self.rt.file).ok()?;
        let file = &self.rt.file;
        let rels = read_relationships(file).ok()?;
        let routes = routes(&rels);
        let mut path = Vec::new();
        let mut at = from;
        while at != to && path.len() <= rels.rels.len() {
            let rel = &rels.rels.get(routes.get(&at)?.get(&to)?)?.def;
            path.push(rel);
            at = rel.other(at)?;
        }
        let mut owned = BTreeMap::new();
        for o in std::iter::once(from).chain(path.iter().flat_map(|d| [d.occ1, d.occ2])) {
            let t = *self.schema.tables.get(&o)?;
            if let std::collections::btree_map::Entry::Vacant(e) = owned.entry(o) {
                e.insert(table_data(file, t).ok()?);
            }
        }
        let data = owned.iter().map(|(&o, d)| (o, d)).collect();
        let l = cal02::Locale {
            decimal: self.loc.decimal_sep,
            month_first: false,
        };
        let ids = resolve(&path, from, &current, &data, &l)?;
        Some((ids, owned.remove(&to)?))
    }
}

impl Context for Live<'_> {
    fn field(&self, table: Option<&str>, name: &str) -> Result<Value, u32> {
        self.field_rep(table, name, 1)
    }

    fn field_rep(&self, table: Option<&str>, name: &str, rep: i64) -> Result<Value, u32> {
        let names = &self.schema.names;
        let Some(r) = names.field_id(table, name) else {
            let known = table.is_none_or(|t| {
                names
                    .occurrences
                    .iter()
                    .any(|o| o.1.to_lowercase() == t.to_lowercase())
            });
            return Err(if known { 102 } else { 106 });
        };
        let Ok(rep) = u16::try_from(rep) else {
            return Ok(Value::empty());
        };
        let kind = self
            .schema
            .tables
            .get(&r.occurrence)
            .and_then(|t| self.schema.kinds.get(&(*t, r.field)))
            .copied()
            .unwrap_or((None, false));
        Ok(self.typed(kind, self.value(r, rep).unwrap_or_default()))
    }

    fn variable(&self, name: &str, rep: i64) -> Value {
        self.rt.variable(name, rep)
    }

    fn set_variable(&mut self, name: &str, rep: i64, value: Value) {
        self.rt.set_variable(name, rep, value);
    }

    fn get(&self, param: &str) -> Value {
        let rt = &*self.rt;
        let b = &rt.window().record;
        let ids = || record_ids(&rt.file, b.table).unwrap_or_default();
        let occ_name = || {
            self.schema
                .names
                .occurrence_name(self.ctx)
                .unwrap_or_default()
        };
        match param.to_ascii_lowercase().as_str() {
            "scriptparameter" => rt.script_parameter(),
            "scriptname" => text(rt.script_name()),
            "scriptresult" => rt.script_result(),
            "lasterror" => text(rt.last_error()),
            "transactionopenstate" => text(rt.transaction_open_state()),
            "errorcapturestate" => text(u8::from(rt.error_capture())),
            "allowabortstate" => text(u8::from(rt.user_abort())),
            "recordnumber" => text(rt.record_number()),
            "recordid" => text(rt.record_id()),
            "foundcount" => text(rt.found_count()),
            "totalrecordcount" => text(ids().len()),
            "sortstate" => text(rt.sort_state()),
            "recordopenstate" => text(b.open_state()),
            "recordopencount" => text(
                rt.windows()
                    .iter()
                    .filter(|w| w.record.open_state() != 0)
                    .count(),
            ),
            "recordmodificationcount" => text(
                b.record(&rt.file)
                    .ok()
                    .and_then(|r| mod_count(&r).ok())
                    .unwrap_or(0),
            ),
            "layoutname" => text(rt.layout_name().unwrap_or_else(occ_name)),
            "layouttablename" => text(rt.layout_table_name().unwrap_or_else(occ_name)),
            "layoutnumber" => text(rt.layout_number().unwrap_or(1)),
            "layoutcount" => text(rt.layout_count()),
            // CAL-34 §2.2: the Data Viewer (no script) does not see the
            // active field.
            "activefieldcontents"
            | "activefieldname"
            | "activefieldtablename"
            | "activelayoutobjectname"
            | "activeselectionstart"
            | "activeselectionsize"
                if rt.depth() == 0 =>
            {
                text("")
            }
            "activerepetitionnumber" | "activeportalrownumber" if rt.depth() == 0 => text(0),
            "activefieldcontents" => text(rt.active_field_contents()),
            "activefieldname" => text(rt.active_field_name()),
            "activefieldtablename" => text(rt.active_field_table_name()),
            "activerecordnumber" => text(rt.record_number()),
            "activerepetitionnumber" => text(rt.active_repetition_number()),
            "activeportalrownumber" => text(rt.active_portal_row_number()),
            "activelayoutobjectname" => text(rt.active_layout_object_name()),
            "activeselectionstart" => text(
                rt.active_selection_start()
                    .map_or_else(String::new, |n| n.to_string()),
            ),
            "activeselectionsize" => text(
                rt.active_selection_size()
                    .map_or_else(String::new, |n| n.to_string()),
            ),
            "windowname" => text(rt.window().name.as_deref().unwrap_or(self.window_name)),
            "windowmode" => text(rt.window_mode()),
            "pagenumber" => text(rt.get_page_number()),
            "lastmessagechoice" => text(rt.last_message_choice()),
            "triggerkeystroke" => text(rt.trigger_keystroke()),
            "windowtop" => text(rt.window_geometry().0),
            "windowleft" => text(rt.window_geometry().1),
            "windowwidth" => text(rt.window_geometry().2),
            "windowheight" => text(rt.window_geometry().3),
            "windowzoomlevel" => text(rt.window_zoom_level()),
            "layoutviewstate" => text(rt.layout_view_state()),
            "textrulervisible" => text(u8::from(rt.text_ruler_visible())),
            "layoutaccess" => text(2),
            "statusareastate" => text(rt.window().chrome.status_area_state()),
            "menubarstate" => text(rt.window().chrome.menubar_state()),
            "allowformattingbarstate" => text(u8::from(rt.window().chrome.formatting_bar)),
            "custommenusetname" => text(&rt.window().chrome.menu_set),
            "windowstyle" => text(rt.window().chrome.style),
            "windowvisible" => text(u8::from(rt.window().chrome.visible)),
            "windowuuid" => text(&rt.window().chrome.uuid),
            "windowcontentheight" => text(rt.window().content_size().0),
            "windowcontentwidth" => text(rt.window().content_size().1),
            "filename" => text(Design::file_name(self)),
            "filepath" => text(file_url(&rt.path)),
            "filesize" => text(rt.file.len()),
            p => {
                if let Some(v) = (self.clock)().get(p) {
                    return v;
                }
                self.system
                    .iter()
                    .find(|(k, _)| k.eq_ignore_ascii_case(p))
                    .map_or_else(|| cal01::get_default(param), |(_, v)| v.clone())
            }
        }
    }

    fn design(&self) -> Option<&dyn Design> {
        Some(self)
    }

    /// CAL-41a: every record of the occurrence's table (not the found
    /// set), in creation order; stored values typed by the field's (result)
    /// type in the file's locale, text that does not convert staying text.
    /// Unstored fields read empty. A local occurrence only.
    fn sql_table(&self, name: &str) -> Option<SqlTable> {
        let names = &self.schema.names;
        let (occ, _) = names
            .occurrences
            .iter()
            .find(|(_, n)| n.to_lowercase() == name.to_lowercase())?;
        let table = *self.schema.tables.get(occ)?;
        let data = table_data(&self.rt.file, table).ok()?;
        let fields: Vec<(u16, &String, Option<DataType>)> = names
            .fields
            .iter()
            .filter(|(o, ..)| o == occ)
            .filter_map(|(_, f, n)| {
                let id = u16::try_from(*f).ok()?;
                Some((id, n, data.types.get(&id).copied()))
            })
            .collect();
        let typed = |t, s| self.typed_full(t, s);
        let rows = data
            .records
            .iter()
            .map(|(_, rec)| {
                fields
                    .iter()
                    .map(|&(id, _, t)| {
                        let v = data
                            .globals
                            .get(&id)
                            .or_else(|| rec.fields.get(&id)?.get(&1))
                            .cloned()
                            .unwrap_or_default();
                        typed(t, v)
                    })
                    .collect()
            })
            .collect();
        Some(SqlTable {
            ids: None,
            columns: fields
                .iter()
                .map(|(_, n, t)| {
                    (
                        (*n).clone(),
                        t.map_or_else(String::new, |t| format!("{t:?}")),
                    )
                })
                .collect(),
            rows,
        })
    }

    /// CAL-21: the front window's found set.
    fn found_ids(&self) -> Vec<u64> {
        self.rt.found_ids().into_iter().map(u64::from).collect()
    }

    /// The function's formula as `05` shows it, its parameters as names.
    fn custom_function(&self, name: &str) -> Option<CustomFunction> {
        let (id, _) = self.schema.names.custom_function_id(name)?;
        let def = &self.schema.functions.get(&id)?.def;
        let names = NameTable {
            parameters: def.params.clone(),
            ..self.schema.names.clone()
        };
        let toks = decode(&def.source, Form::Source).ok()?;
        Some(CustomFunction {
            name: def.name.clone(),
            params: def.params.clone(),
            body: crate::source_text(&toks, self.loc, &names).ok()?,
        })
    }

    fn current_year(&self) -> i32 {
        current_year()
    }

    /// LAY-05: the object's field on the current record, typed.
    fn self_value(&self) -> Option<Value> {
        let r = self.this?;
        let table = self.schema.tables.get(&r.occurrence)?;
        let ty = self.schema.kinds.get(&(*table, r.field)).and_then(|k| k.0);
        Some(self.typed_full(ty, self.value(r, 1).unwrap_or_default()))
    }
}

/// A relationship operator as `RelationInfo` writes it (🔸 `x` for the
/// cartesian product).
fn op_text(op: Op) -> String {
    match op {
        Op::Eq => "=",
        Op::Ne => "≠",
        Op::Lt => "<",
        Op::Le => "≤",
        Op::Gt => ">",
        Op::Ge => "≥",
        Op::All => "x",
        Op::Other(_) => "?",
    }
    .into()
}

impl Design for Live<'_> {
    fn file_name(&self) -> String {
        let n = self.rt.file_name();
        if n.is_empty() {
            self.window_name.to_string()
        } else {
            n
        }
    }
    fn database_names(&self) -> Vec<String> {
        let mut v = self.rt.database_names();
        if let Some(first) = v.first_mut() {
            *first = Design::file_name(self);
        }
        v
    }
    fn window_names(&self) -> Vec<String> {
        let own = Design::file_name(self);
        self.rt
            .windows()
            .iter()
            .rev()
            .map(|w| w.name.clone().unwrap_or_else(|| own.clone()))
            .filter(|n| !n.is_empty())
            .collect()
    }
    /// SCH-05 v1.4: every file's windows in stacking order, front first.
    fn all_windows(&self) -> Vec<(String, String)> {
        self.rt.all_windows(&Design::file_name(self))
    }
    fn context_occurrence(&self) -> Option<u32> {
        Some(self.ctx)
    }
    fn tables(&self) -> Vec<BaseTable> {
        read_catalog(&self.rt.file, &TABLES)
            .map(|c| {
                c.list()
                    .into_iter()
                    .map(|e| BaseTable {
                        id: e.id,
                        name: e.name.clone(),
                        comment: String::new(),
                    })
                    .collect()
            })
            .unwrap_or_default()
    }
    fn occurrences(&self) -> Vec<design::Occurrence> {
        let sources = read_sources(&self.rt.file).unwrap_or_default();
        read_occurrences(&self.rt.file)
            .unwrap_or_default()
            .into_values()
            .map(|o| {
                let (table, file) = match o.def {
                    Some(d) if d.source == 0 => (d.table, String::new()),
                    Some(d) => (
                        0,
                        sources
                            .get(&d.source)
                            .map(|s| s.name.clone())
                            .unwrap_or_default(),
                    ),
                    None => (0, String::new()),
                };
                design::Occurrence {
                    id: o.id,
                    name: o.name,
                    table,
                    file,
                }
            })
            .collect()
    }
    fn fields(&self, table: u32) -> Vec<design::Field> {
        if table == 0 {
            return Vec::new();
        }
        let Ok(fc) = read_fields(&self.rt.file, table) else {
            return Vec::new();
        };
        fc.list()
            .into_iter()
            .map(|f| {
                let d = f.definition;
                design::Field {
                    id: f.id,
                    name: f.name.clone(),
                    kind: d.and_then(|d| d.kind()).map_or("", |k| k.word()).into(),
                    data_type: d
                        .and_then(|d| d.data_type())
                        .map_or("", |t| t.word())
                        .into(),
                    indexed: d.is_some_and(|d| d.options().indexed()),
                    repetitions: d.map_or(1, |d| u32::from(d.repetitions())),
                    comment: f.comment.clone().unwrap_or_default(),
                }
            })
            .collect()
    }
    fn layouts(&self) -> Vec<design::Layout> {
        let all = read_layouts(&self.rt.file).unwrap_or_default();
        read_layout_list(&self.rt.file)
            .unwrap_or_default()
            .into_iter()
            .map(|(id, name)| design::Layout {
                id,
                name,
                occurrence: all.get(&id).and_then(|e| e.occurrence()).unwrap_or(0),
            })
            .collect()
    }
    fn layout_objects(&self, layout: u32) -> Vec<LayoutObject> {
        let Ok(objs) = read_objects(&self.rt.file, layout) else {
            return Vec::new();
        };
        // LAY-01 v1.5: the stacking order holds the top-level objects only;
        // objects inside containers follow in stored order.
        let order: Vec<&fmstore::layouts::Object> = objs
            .stacking
            .iter()
            .filter_map(|&id| objs.get(id))
            .chain(
                objs.objects
                    .iter()
                    .filter(|o| !objs.stacking.contains(&o.id)),
            )
            .collect();
        let portals = || objs.objects.iter().filter(|p| p.portal.is_some());
        let portal_of = |o: &fmstore::layouts::Object| {
            portals()
                .find(|p| p.portal.and_then(|p| p.first_object) == Some(o.id))
                .or_else(|| portals().next())
                .map(|p| p.id)
        };
        // LAY-06: the front window's display area over the layout's size.
        let entry = read_layouts(&self.rt.file)
            .ok()
            .and_then(|mut l| l.remove(&layout));
        let size = (
            entry
                .as_ref()
                .and_then(|e| e.width())
                .unwrap_or(DEFAULT_WIDTH),
            entry.as_ref().and_then(|e| e.height()).unwrap_or(0.0),
        );
        let w = self.rt.window();
        let area = display_area((f64::from(w.width), f64::from(w.height)), size);
        let px = |b: fmstore::layouts::Bounds| {
            [b.left, b.top, b.right, b.bottom].map(|x| x.round() as i64)
        };
        let view = |o: &fmstore::layouts::Object| {
            // §2.8: a container's objects are stored relative to it.
            let mut o = o.clone();
            o.bounds = objs.absolute_bounds(o.id);
            let o = &o;
            let b = o.bounds;
            LayoutObject {
                // v1.4 §2.9: the runtime's name, else the stored one.
                name: self
                    .rt
                    .object_names
                    .get(&(layout, o.id))
                    .or(o.name.as_ref())
                    .cloned()
                    .unwrap_or_default(),
                field: o.field.map(|f| (f.field.occurrence, f.field.field)),
                container: o.portal.is_some()
                    || !o.children.is_empty()
                    || matches!(
                        o.kind,
                        OBJ_TAB_PANEL
                            | OBJ_SLIDE_PANEL
                            | OBJ_POPOVER_BUTTON
                            | OBJ_POPOVER
                            | OBJ_BUTTON_BAR
                    ),
                front: objs.is_front(o.id),
                children: Vec::new(),
                bounds: b.map_or([0; 4], px),
                shown: o.bounds_in(size, area).map(px),
                // NET-05: a web viewer's page (`source`) and DOM
                // (`content`, in `style`).
                text: match o.kind {
                    OBJ_WEB_VIEWER => self.rt.web_viewer_source(layout, o.id),
                    _ => o.text.clone(),
                },
                literal: !live_text(o),
                // LAY-06 v1.7 §2.5 (V25): degrees (2700 → 270), also the
                // fifth value of `bounds`, whose rectangle is the stored,
                // rotated one.
                rotation: (o.rotation() / 10) as i64,
                repetitions: o
                    .field
                    .and_then(|f| f.repetitions)
                    .map_or(1, |n| u32::try_from(n).unwrap_or(1)),
                vertical: true,
                style: match o.field.map(|f| f.display.unwrap_or(DISPLAY_EDIT)) {
                    Some(DISPLAY_EDIT) => "Standard".into(),
                    _ if o.kind == OBJ_WEB_VIEWER => (self.rt.web_content)(layout, o.id),
                    _ => String::new(),
                },
                kind: match o.kind {
                    OBJ_FIELD => "field",
                    OBJ_TEXT => "text",
                    OBJ_LINE => "line",
                    OBJ_RECTANGLE => "rectangle",
                    OBJ_PORTAL => "portal",
                    OBJ_BUTTON => "button",
                    OBJ_TAB_CONTROL => "tab control",
                    OBJ_TAB_PANEL => "tab panel",
                    OBJ_SLIDE_CONTROL => "slide control",
                    OBJ_SLIDE_PANEL => "slide panel",
                    OBJ_POPOVER_BUTTON => "popover button",
                    OBJ_POPOVER => "popover",
                    OBJ_BUTTON_BAR => "button bar",
                    OBJ_WEB_VIEWER => "web viewer",
                    _ => "",
                }
                .into(),
                format: self
                    .rt
                    .object_formats
                    .get(&(layout, o.id))
                    .cloned()
                    .or_else(|| o.format.as_deref().and_then(decode_format)),
                hide: o
                    .hide
                    .as_ref()
                    .and_then(|c| decode_calc(c, self.loc, &self.schema.names).ok()),
            }
        };
        let mut top: Vec<(u32, LayoutObject)> = order
            .iter()
            .filter(|o| !o.in_portal() || portal_of(o).is_none())
            .filter(|o| objs.parent(o.id).is_none() && objs.button_of(o.id).is_none())
            .filter_map(|o| Some((o.id, nest(&objs, o.id, &view, objs.objects.len())?)))
            .collect();
        for o in order.iter().filter(|o| o.in_portal()) {
            if let Some(p) = portal_of(o)
                && let Some(t) = top.iter_mut().find(|t| t.0 == p)
            {
                t.1.children.push(view(o));
            }
        }
        top.into_iter().map(|t| t.1).collect()
    }
    fn scripts(&self) -> Vec<(u32, String)> {
        let all = scripts::read_scripts(&self.rt.file).unwrap_or_default();
        let order = scripts::read_script_header(&self.rt.file)
            .map(|h| h.order.into_values().collect::<Vec<_>>())
            .unwrap_or_default();
        order
            .into_iter()
            .filter_map(|id| all.get(&id))
            .filter(|e| e.kind() == scripts::Kind::Script)
            .map(|e| (e.id, e.name.clone()))
            .collect()
    }
    fn value_lists(&self) -> Vec<(u32, String)> {
        ValueListFile::value_lists(self)
            .into_values()
            .map(|l| (l.id, l.name))
            .collect()
    }
    fn value_list_items(&self, id: u32) -> Vec<String> {
        ValueListFile::value_lists(self)
            .get(&id)
            .map(|l| items_of(self, l, 0))
            .unwrap_or_default()
    }
    /// LAY-03: the stored text, for « Tel que saisi ».
    fn field_text(&self, occurrence: u32, field: u32) -> Option<String> {
        self.value(FieldRef { occurrence, field }, 1)
    }
    /// LAY-09 §2.2: merge fields (the related record's value for a
    /// related field), `$`/`$$` variables, the record number, today and
    /// now from the clock (at each read), the page in preview, else `?`
    /// (PRN-01, LAY-09) for the page number; anything
    /// else as stored.
    fn merge_text(&self, stored: &str) -> String {
        merge::scan(stored, |open, inner| {
            if open == '<' {
                if inner.starts_with('$') {
                    return Some(self.rt.variable(inner, 1).to_text(self.loc));
                }
                let r = merge::decode_ref(inner)?;
                let r = FieldRef {
                    occurrence: r.occurrence,
                    field: r.field,
                };
                self.schema.tables.get(&r.occurrence)?;
                return Some(self.value(r, 1).unwrap_or_default());
            }
            let get = |p| Context::get(self, p).to_text(self.loc);
            match inner.parse().ok()? {
                SYM_PAGE => Some(self.rt.page_number().map_or("?".into(), |n| n.to_string())),
                SYM_RECORD => Some(get("RecordNumber")),
                SYM_DATE => Some(get("CurrentDate")),
                SYM_TIME => Some(get("CurrentTime")),
                // LAY-09 v1.11 §2.1.3: `{{1000 + Get code}}`.
                n => crate::codes::get_param(u8::try_from(n.checked_sub(1000)?).ok()?).map(get),
            }
        })
    }
    /// CAL-21: the front window's layout (Go to Layout).
    fn current_layout(&self) -> Option<u32> {
        self.rt.window().layout
    }
    fn relationships(&self) -> Vec<design::Relationship> {
        read_relationships(&self.rt.file)
            .map(|r| {
                r.rels
                    .into_values()
                    .map(|r| design::Relationship {
                        left: r.def.occ1,
                        right: r.def.occ2,
                        predicates: r
                            .def
                            .criteria
                            .iter()
                            .map(|c| (c.field1, op_text(c.op), c.field2))
                            .collect(),
                    })
                    .collect()
            })
            .unwrap_or_default()
    }
}

/// SCH-06 items through the runtime: local records only.
impl ValueListFile for Live<'_> {
    fn value_lists(&self) -> BTreeMap<u32, ValueList> {
        read_value_lists(&self.rt.file).unwrap_or_default()
    }
    fn field(&self, occurrence: u32, field: u32) -> Option<(DataType, Lang)> {
        let table = *self.schema.tables.get(&occurrence)?;
        let fc = read_fields(&self.rt.file, table).ok()?;
        let d = fc.fields.get(&field)?.definition?;
        let lang = d.options().index_lang().lang().unwrap_or(Lang::Default);
        Some((d.data_type()?, lang))
    }
    fn records(&self, occurrence: u32) -> Vec<RecordId> {
        self.schema
            .tables
            .get(&occurrence)
            .and_then(|t| record_ids(&self.rt.file, *t).ok())
            .map(|ids| ids.into_iter().map(RecordId::from).collect())
            .unwrap_or_default()
    }
    fn value(&self, occurrence: u32, record: RecordId, field: u32) -> String {
        let get = || {
            let table = *self.schema.tables.get(&occurrence)?;
            let path = record_path(table, u32::try_from(record).ok()?)?;
            let r = read_record(&self.rt.file, &path).ok()?;
            r.fields.get(&u16::try_from(field).ok()?)?.get(&1).cloned()
        };
        get().unwrap_or_default()
    }
    fn related(&self, from: u32, occurrence: u32) -> Vec<RecordId> {
        self.related(from, occurrence)
            .map(|(ids, _)| ids.into_iter().map(RecordId::from).collect())
            .unwrap_or_default()
    }
}
