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
//!   SCR-11: `ActiveFieldName`, `ActiveRepetitionNumber`,
//!   `ActivePortalRowNumber` and `ActiveLayoutObjectName` from the front
//!   window's [`fmstore::runtime::Active`]. The context occurrence is the
//!   front window's layout's when it has one.
//!
//! The schema is read once per [`ScriptCalc`] (scripts do not change it)
//! and each decoded formula is cached, so deep call chains do not rescan
//! the file.

use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

use cal01::{Context, CustomFunction, Expr, LocaleElements, Value};
use fmstore::fields::{DataType, read_fields};
use fmstore::occurrences::read_occurrences;
use fmstore::records::{mod_count, read_global_rep, record_ids};
use fmstore::relations::{read_relationships, resolve, routes, table_data};
use fmstore::runtime::{Calc, Runtime};
use fmstore::scripts;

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

/// The runtime's evaluator over cal01 (module notes).
pub struct ScriptCalc {
    pub loc: &'static LocaleElements,
    /// `Get ( WindowName )`: the file name without extension (CAL-33).
    pub window_name: String,
    schema: Option<Schema>,
    /// (context occurrence, `05`, `06`) → expression.
    cache: HashMap<(u32, Vec<u8>, Vec<u8>), Rc<Expr>>,
}

impl ScriptCalc {
    pub fn new(loc: &'static LocaleElements, window_name: impl Into<String>) -> Self {
        Self {
            loc,
            window_name: window_name.into(),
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
        if self.schema.is_none() {
            self.schema = Some(Schema::read(&rt.file).map_err(|_| 1200u16)?);
        }
        let Some(schema) = self.schema.as_mut() else {
            return Err(1200);
        };
        let ctx = rt
            .context_occurrence()
            .filter(|o| schema.tables.contains_key(o))
            .unwrap_or_else(|| schema.context(rt.window().record.table));
        let key = (ctx, f.source.clone(), f.exec.clone());
        let expr = match self.cache.get(&key) {
            Some(e) => Rc::clone(e),
            None => {
                schema.names.context = ctx;
                let e = decode_calc(f, self.loc, &schema.names).map_err(|e| match e {
                    Error::Unresolved(_) => 102u16,
                    _ => 1200,
                })?;
                let e = Rc::new(e);
                self.cache.insert(key, Rc::clone(&e));
                e
            }
        };
        schema.names.context = ctx;
        let mut live = Live {
            rt,
            schema,
            ctx,
            loc: self.loc,
            window_name: &self.window_name,
        };
        cal01::eval(&expr, self.loc, &mut live)
            .result
            .map_err(step_code)
    }

    fn text(&self, v: &Value) -> String {
        v.to_text(self.loc)
    }

    /// CAL-02 §2.8: a non-zero number; an error value (`?`) is true, as in
    /// an If test (CAL-04 §2.2).
    fn truth(&self, v: &Value) -> bool {
        let l = self.l02();
        match v {
            Value::Invalid { temporal } => !temporal,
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
}

/// cal01's view of the runtime during one evaluation.
struct Live<'a> {
    rt: &'a mut Runtime,
    schema: &'a Schema,
    ctx: u32,
    loc: &'static LocaleElements,
    window_name: &'a str,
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
        // Related: the route from the context, hop by hop.
        let file = &self.rt.file;
        let rels = read_relationships(file).ok()?;
        let routes = routes(&rels);
        let mut path = Vec::new();
        let mut at = self.ctx;
        while at != r.occurrence && path.len() <= rels.rels.len() {
            let rel = &rels.rels.get(routes.get(&at)?.get(&r.occurrence)?)?.def;
            path.push(rel);
            at = rel.other(at)?;
        }
        let mut owned = BTreeMap::new();
        for o in std::iter::once(self.ctx).chain(path.iter().flat_map(|d| [d.occ1, d.occ2])) {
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
        let first = *resolve(&path, self.ctx, &current, &data, &l)?.first()?;
        let rec = &owned[&r.occurrence]
            .records
            .iter()
            .find(|x| x.0 == first)?
            .1;
        rec.fields.get(&fid)?.get(&rep).cloned()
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
            "activefieldname" => text(rt.active_field_name()),
            "activerepetitionnumber" => text(rt.active_repetition_number()),
            "activeportalrownumber" => text(rt.active_portal_row_number()),
            "activelayoutobjectname" => text(rt.active_layout_object_name()),
            "windowname" => text(rt.window().name.as_deref().unwrap_or(self.window_name)),
            "windowmode" => text(rt.window_mode()),
            "lastmessagechoice" => text(rt.last_message_choice()),
            _ => cal01::get_default(param),
        }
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
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        1970 + i32::try_from(secs / 31_556_952).unwrap_or(0)
    }
}
