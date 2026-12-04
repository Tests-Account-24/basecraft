//! Evaluator: operators, name resolution, Let/While scopes, and the
//! [`Context`] the host implements to supply fields, variables and `Get()`.

use crate::ast::{BinOp, Expr, UnOp};
use crate::error::{EvalError, code};
use crate::functions;
use crate::num::{self, Precision};
use crate::schema::{Rows, Schema};
use crate::value::{Locale, LocaleScope, Value, from_cal, to_cal};
use std::cmp::Ordering;
use std::collections::HashMap;
use std::sync::Arc;

pub type R = Result<Value, EvalError>;

/// A custom function (File › Manage › Custom Functions).
#[derive(Clone, Debug, PartialEq)]
pub struct CustomFunction {
    pub name: String,
    pub params: Vec<String>,
    /// The calculation; `None` when it does not parse.
    pub body: Option<Expr>,
    /// Its text, as given to [`CustomFunction::new`].
    pub formula: String,
}

impl CustomFunction {
    /// Parses `formula`; `custom(name)` gives the parameter count of the
    /// other custom functions it may call.
    pub fn new(
        name: &str,
        params: Vec<String>,
        formula: &str,
        custom: crate::parser::Custom,
    ) -> Self {
        let n = params.len();
        let custom = |f: &str| {
            if f.eq_ignore_ascii_case(name) {
                Some(n)
            } else {
                custom(f)
            }
        };
        let body = crate::parser::parse_function(formula, &params, &custom, fmlocale::en_us()).ok();
        CustomFunction {
            name: name.into(),
            params,
            body,
            formula: formula.into(),
        }
    }
}

/// Custom function calls one calculation may make: FileMaker Pro 26
/// returns "?" on the 50,000th (nested or not; an Evaluate counts its
/// own), and EvaluationError cannot catch it.
pub const CUSTOM_CALL_LIMIT: u32 = 50_000;

/// Message of the error past [`CUSTOM_CALL_LIMIT`].
pub const CUSTOM_LIMIT: &str = "custom functions called too many times";

/// What the engine needs from its host. Field and table names arrive as
/// written in the formula; FileMaker treats them case-insensitively.
pub trait Context {
    /// One repetition (1-based) of a field.
    fn field(&mut self, table: Option<&str>, name: &str, repetition: usize) -> R {
        let _ = repetition;
        Err(EvalError::new(
            code::FIELD_MISSING,
            format!(
                "field {}{name} is missing",
                table.map(|t| format!("{t}::")).unwrap_or_default()
            ),
        ))
    }

    /// Every value a field reference stands for in an aggregate: the related
    /// records' values for a related field, or the repetitions of a repeating
    /// field. Defaults to the single value.
    fn field_values(&mut self, table: Option<&str>, name: &str) -> Result<Vec<Value>, EvalError> {
        Ok(vec![self.field(table, name, 1)?])
    }

    /// Extend ( field ): in repetition n of a repeating calculation, the
    /// value of a non-repeating field (which a plain reference only sees in
    /// repetition 1). Defaults to the plain reference.
    fn extended(&mut self, table: Option<&str>, name: &str) -> R {
        self.field(table, name, 1)
    }

    /// The file's custom function `name` (case-insensitive).
    fn custom_function(&self, name: &str) -> Option<Arc<CustomFunction>> {
        let _ = name;
        None
    }

    /// `Get(flag)`; `None` falls back to the engine's built-in flags.
    fn get(&mut self, flag: &str) -> Option<Value> {
        let _ = flag;
        None
    }

    /// `$local` and `$$global` variables; `name` includes the dollar signs.
    fn variable(&mut self, name: &str, repetition: usize) -> Value;
    fn set_variable(&mut self, name: &str, repetition: usize, value: Value);

    // ---- design and records. The defaults answer "not available", which
    // is what a host without the data should say.

    /// Design of the open file `file` (`""` means the current file).
    /// `None` when no such file is open.
    fn schema(&mut self, file: &str) -> Option<Arc<Schema>> {
        let _ = file;
        None
    }

    /// The table occurrence unqualified field names resolve in.
    fn current_occurrence(&mut self) -> Option<String> {
        None
    }

    /// GetNthRecord: a field's value in record `n` (1-based) of the found
    /// set, or of the related set for a related field.
    fn nth_record(&mut self, table: Option<&str>, name: &str, repetition: usize, n: usize) -> R {
        let _ = (table, name, repetition, n);
        Err(unavailable("GetNthRecord"))
    }

    /// LookupNext: the related value from the next lower or higher match.
    fn lookup_next(&mut self, table: Option<&str>, name: &str, higher: bool) -> R {
        let _ = (table, name, higher);
        Err(unavailable("LookupNext"))
    }

    /// GetSummary: `summary` for the current group of `break_field`, or for
    /// the whole found set when both are the same field. Each is
    /// (table occurrence, field).
    fn summary(&mut self, summary: (Option<&str>, &str), break_field: (Option<&str>, &str)) -> R {
        let _ = (summary, break_field);
        Err(unavailable("GetSummary"))
    }

    /// `Self`: the value of the object whose calculation is running.
    fn self_value(&mut self) -> R {
        Err(unavailable("Self"))
    }

    /// Record IDs of the found set of `table` (`None`: the current one), in
    /// found-set order.
    fn record_ids(&mut self, table: Option<&str>) -> Result<Vec<u64>, EvalError> {
        let _ = table;
        Err(unavailable("GetRecordIDsFromFoundSet"))
    }

    /// ExecuteSQL: every record of a table occurrence, one value per column.
    /// Empty values are SQL NULL.
    fn rows(&mut self, table: &str) -> Result<Rows, EvalError> {
        Err(EvalError::new(
            code::TABLE_MISSING,
            format!("table {table} is missing"),
        ))
    }

    /// Functions that need the platform, the window or a service: Location,
    /// LocationValues, GetSensor, RangeBeacons, Furigana, GetLiveText,
    /// GetLiveTextAsJSON, ReadQRCode, GetTextFromPDF, GetThumbnail,
    /// GetAVPlayerAttribute, GetAddonInfo, GetPersistentData,
    /// ListPersistentDataIDs, GetLayoutObjectAttribute,
    /// GetLayoutObjectOwnerInfo, GetEmbedding, GetTokenCount, ComputeModel,
    /// PredictFromModel, GetModelAttributes, GetRAGSpaceInfo. `name` is the
    /// function's canonical name; `None` means not available here.
    fn host_function(&mut self, name: &str, args: &[Value]) -> Option<R> {
        let _ = (name, args);
        None
    }

    /// The file's locale: text forms of dates and times both ways, and
    /// DayName / MonthName.
    fn locale(&self) -> Locale {
        fmlocale::en_us()
    }

    /// The locale formulas are written in (decimal and parameter
    /// separators). Formulas decompiled from a file are en-US whatever
    /// the file's locale.
    fn formula_locale(&self) -> Locale {
        fmlocale::en_us()
    }

    /// The system locale (`Get ( SystemLocaleElements )`): the host's
    /// [`fmlocale::system_locale`].
    fn system_locale(&self) -> Locale {
        fmlocale::system_locale()
    }
}

/// FileMaker's answer on a platform without the feature.
pub fn unavailable(what: &str) -> EvalError {
    EvalError::new(code::UNAVAILABLE, format!("{what} is not available here"))
}

/// In-memory context for tests and tools. Keys are lower-case
/// `table::field` (or just `field`).
#[derive(Debug)]
pub struct MemoryContext {
    pub fields: HashMap<String, Vec<Value>>,
    pub flags: HashMap<String, Value>,
    pub vars: HashMap<(String, usize), Value>,
    /// Answers every file name.
    pub schema: Option<Arc<Schema>>,
    pub current_occurrence: Option<String>,
    /// Records by lower-case table occurrence name; record IDs are 1, 2...
    pub tables: HashMap<String, Rows>,
    /// GetSummary results keyed `summary|break` (lower-case field keys).
    pub summaries: HashMap<String, Value>,
    pub self_value: Option<Value>,
    /// Custom functions by lower-case name.
    pub custom: HashMap<String, Arc<CustomFunction>>,
    /// File locale, also the locale formulas are typed in.
    pub locale: Locale,
}

impl Default for MemoryContext {
    fn default() -> Self {
        MemoryContext {
            fields: HashMap::new(),
            flags: HashMap::new(),
            vars: HashMap::new(),
            schema: None,
            current_occurrence: None,
            tables: HashMap::new(),
            summaries: HashMap::new(),
            self_value: None,
            custom: HashMap::new(),
            locale: fmlocale::en_us(),
        }
    }
}

fn field_key(table: Option<&str>, name: &str) -> String {
    match table {
        Some(t) => format!("{t}::{name}").to_lowercase(),
        None => name.to_lowercase(),
    }
}

impl MemoryContext {
    pub fn with_field(mut self, name: &str, values: Vec<Value>) -> Self {
        self.fields.insert(name.to_lowercase(), values);
        self
    }
}

impl Context for MemoryContext {
    fn locale(&self) -> Locale {
        self.locale
    }

    fn formula_locale(&self) -> Locale {
        self.locale
    }

    fn custom_function(&self, name: &str) -> Option<Arc<CustomFunction>> {
        self.custom.get(&name.to_lowercase()).cloned()
    }

    fn field(&mut self, table: Option<&str>, name: &str, repetition: usize) -> R {
        match self.fields.get(&field_key(table, name)) {
            Some(v) => Ok(v
                .get(repetition.wrapping_sub(1))
                .cloned()
                .unwrap_or_else(Value::empty)),
            None => Err(EvalError::new(
                code::FIELD_MISSING,
                format!("field {name} is missing"),
            )),
        }
    }

    fn field_values(&mut self, table: Option<&str>, name: &str) -> Result<Vec<Value>, EvalError> {
        self.fields
            .get(&field_key(table, name))
            .cloned()
            .ok_or_else(|| EvalError::new(code::FIELD_MISSING, format!("field {name} is missing")))
    }

    fn get(&mut self, flag: &str) -> Option<Value> {
        self.flags.get(&flag.to_lowercase()).cloned()
    }

    fn variable(&mut self, name: &str, repetition: usize) -> Value {
        self.vars
            .get(&(name.to_lowercase(), repetition))
            .cloned()
            .unwrap_or_else(Value::empty)
    }

    fn set_variable(&mut self, name: &str, repetition: usize, value: Value) {
        self.vars.insert((name.to_lowercase(), repetition), value);
    }

    fn schema(&mut self, _file: &str) -> Option<Arc<Schema>> {
        self.schema.clone()
    }

    fn current_occurrence(&mut self) -> Option<String> {
        self.current_occurrence.clone()
    }

    /// Related fields come from `fields` (one value per related record);
    /// others from the current occurrence's `tables` rows.
    fn nth_record(&mut self, table: Option<&str>, name: &str, repetition: usize, n: usize) -> R {
        if table.is_some()
            && let Some(v) = self.fields.get(&field_key(table, name))
        {
            return Ok(v
                .get(n.wrapping_sub(1))
                .cloned()
                .unwrap_or_else(Value::empty));
        }
        let to = table
            .map(str::to_string)
            .or(self.current_occurrence.clone());
        let rows = to.and_then(|t| self.tables.get(&t.to_lowercase()));
        let col = rows.and_then(|r| r.columns.iter().position(|c| c.eq_ignore_ascii_case(name)));
        match (rows, col) {
            (Some(r), Some(c)) if repetition == 1 => Ok(r
                .rows
                .get(n.wrapping_sub(1))
                .and_then(|row| row.get(c).cloned())
                .unwrap_or_else(Value::empty)),
            (Some(_), Some(_)) => Ok(Value::empty()),
            _ => Err(EvalError::new(
                code::FIELD_MISSING,
                format!("field {name} is missing"),
            )),
        }
    }

    fn summary(&mut self, s: (Option<&str>, &str), b: (Option<&str>, &str)) -> R {
        let key = format!("{}|{}", field_key(s.0, s.1), field_key(b.0, b.1));
        self.summaries
            .get(&key)
            .cloned()
            .ok_or_else(|| EvalError::new(code::FIELD_MISSING, format!("no summary {key}")))
    }

    fn self_value(&mut self) -> R {
        self.self_value.clone().ok_or_else(|| unavailable("Self"))
    }

    fn record_ids(&mut self, table: Option<&str>) -> Result<Vec<u64>, EvalError> {
        let to = table
            .map(str::to_string)
            .or(self.current_occurrence.clone());
        let rows = self.rows(&to.unwrap_or_default())?;
        Ok((1..=rows.rows.len() as u64).collect())
    }

    fn rows(&mut self, table: &str) -> Result<Rows, EvalError> {
        self.tables
            .get(&table.to_lowercase())
            .cloned()
            .ok_or_else(|| EvalError::new(code::TABLE_MISSING, format!("table {table} is missing")))
    }
}

pub struct Evaluator<'a> {
    pub ctx: &'a mut dyn Context,
    scopes: Vec<HashMap<String, Value>>,
    /// Precision of inexact operations (SetPrecision).
    pub prec: Precision,
    /// Iteration limit for While (SetRecursion).
    pub max_iterations: u64,
    /// Nesting of Evaluate() calls, bounded so self-evaluating text fails
    /// instead of overflowing the stack.
    pub(crate) evaluate_depth: u32,
    /// Custom function calls made so far ([`CUSTOM_CALL_LIMIT`]).
    pub(crate) custom_calls: u32,
    /// Custom function calls not returned yet.
    custom_depth: u32,
    /// An error a function absorbed while still returning a value
    /// (`Count ( 1 ; 1/0 )` is 1, with error 15): EvaluationError reports it.
    pub sticky: Option<EvalError>,
    /// Number ↔ text conversions follow the file locale meanwhile.
    _locale: LocaleScope,
}

/// Named constants usable as bare words in formulas.
pub(crate) fn constant(name: &str) -> Option<Value> {
    let n = name.to_ascii_lowercase();
    let v = match n.as_str() {
        "true" => 1,
        "false" => 0,
        // GetRecordIDsFromFoundSet types (JSONString and JSONNumber: the
        // CAL-18 constants, cal01's)
        "valuenumber" => 0,
        "valuenumberranges" => 3,
        "jsonstringranges" => 4,
        // ConvertToFileMakerPath / ConvertFromFileMakerPath formats
        // (values checked against FileMaker)
        "posixpath" => 1,
        "winpath" => 2,
        "urlpath" => 3,
        // TextStyleAdd / TextStyleRemove styles
        "plain" => 0,
        "strikethrough" => 1,
        "smallcaps" => 2,
        "superscript" => 4,
        "subscript" => 8,
        "uppercase" => 16,
        "lowercase" => 32,
        "titlecase" => 48,
        "wordunderline" => 64,
        "doubleunderline" => 128,
        "bold" => 256,
        "italic" => 512,
        "underline" => 1024,
        "highlightyellow" => 4096,
        "condense" => 8192,
        "extend" => 16384,
        "allstyles" => 32767,
        n => cal01::json_constant(n)?,
    };
    Some(Value::int(v))
}

/// Integer argument (counts, positions, precisions). Limited to ±2^53 so
/// callers can add and subtract small offsets without overflow.
pub fn to_index(v: &Value) -> Result<i64, EvalError> {
    const LIMIT: u64 = 1 << 53;
    num::to_i64(&v.num_or_zero())
        .filter(|i| i.unsigned_abs() <= LIMIT)
        .ok_or_else(|| EvalError::new(code::CANNOT_EVALUATE_NUMBER, "number out of range"))
}

impl<'a> Evaluator<'a> {
    pub fn new(ctx: &'a mut dyn Context) -> Self {
        let locale = LocaleScope::enter(ctx.locale());
        Evaluator {
            ctx,
            scopes: Vec::new(),
            prec: Precision::default(),
            max_iterations: 50_000,
            evaluate_depth: 0,
            custom_calls: 0,
            custom_depth: 0,
            sticky: None,
            _locale: locale,
        }
    }

    pub fn eval(&mut self, e: &Expr) -> R {
        // Recursive custom functions nest 50,000 calls deep: grow the
        // stack instead of overflowing it.
        #[cfg(not(target_arch = "wasm32"))]
        let r = stacker::maybe_grow(256 * 1024, 16 * 1024 * 1024, || self.eval_node(e));
        #[cfg(target_arch = "wasm32")]
        let r = self.eval_node(e);
        // Dates and times show in the file's locale wherever they came from
        // (fields, Get, functions).
        let loc = self.ctx.locale();
        r.map(|v| v.localized(loc))
    }

    fn eval_node(&mut self, e: &Expr) -> R {
        match e {
            Expr::Number(n) => Ok(Value::Number(n.clone())),
            Expr::Text(s) => Ok(Value::Text(s.clone())),
            Expr::Value(r) => r.clone(),
            Expr::List(_) => Err(EvalError::new(
                code::OPERAND_EXPECTED,
                "list usage is not allowed here",
            )),
            Expr::Field {
                table: None,
                name,
                rep: None,
            } => match self.local(name) {
                Some(v) => Ok(v),
                None => match self.ctx.field(None, name, 1) {
                    // A custom function without parameters is written bare.
                    Err(e) if e.code == code::FIELD_MISSING => {
                        match self.ctx.custom_function(name) {
                            Some(f) => self.call_custom(&f, &[]),
                            None => Err(e),
                        }
                    }
                    r => r,
                },
            },
            Expr::Field { table, name, rep } => {
                let rep = self.repetition(rep)?;
                // `field[0]`, as `GetRepetition ( field ; 0 )` (CAL-16 §2.5).
                if rep == 0 {
                    return Err(EvalError::new(
                        code::NUMBER_DOMAIN,
                        "repetition 0 does not exist",
                    ));
                }
                self.ctx.field(table.as_deref(), name, rep)
            }
            Expr::Var { name, rep } => {
                let rep = self.repetition(rep)?;
                Ok(self.ctx.variable(name, rep))
            }
            Expr::Call { name, args } => functions::call(self, name, args),
            Expr::Unary(op, e) => {
                let v = self.eval(e)?.plain();
                Ok(match (op, v) {
                    (UnOp::Not, v) => Value::bool(!v.truth()),
                    // -Date ( … ) and -Time ( … ) are numbers (CAL-15 §2.4);
                    // empty stays empty, a text without a number is 0
                    // (CAL-02 §2.5: -"abc" = 0).
                    (UnOp::Neg, v) if v.is_empty() => v,
                    (UnOp::Neg, v) => Value::num(v.try_num()?.unwrap_or_else(|| num::int(0)).neg()),
                    (UnOp::Plus, v @ (Value::Date(_) | Value::Time(_) | Value::Timestamp(_))) => v,
                    (UnOp::Plus, v) => Value::num(v.num_or_zero()),
                })
            }
            Expr::Binary(op, l, r) => match op {
                BinOp::And => Ok(Value::bool(self.eval(l)?.truth() && self.eval(r)?.truth())),
                BinOp::Or => Ok(Value::bool(self.eval(l)?.truth() || self.eval(r)?.truth())),
                BinOp::Xor => Ok(Value::bool(self.eval(l)?.truth() != self.eval(r)?.truth())),
                _ => {
                    let (l, r) = (self.eval(l)?, self.eval(r)?);
                    binary(*op, l, r, &self.prec, self.ctx.locale())
                }
            },
        }
    }

    /// Calls custom function `f`: its parameters are evaluated here, then
    /// its calculation runs with only them as variables.
    pub fn call_custom(&mut self, f: &CustomFunction, args: &[Expr]) -> R {
        match args.len().cmp(&f.params.len()) {
            Ordering::Less => {
                return Err(EvalError::new(
                    code::TOO_FEW_PARAMS,
                    format!("too few parameters in {}", f.name),
                ));
            }
            Ordering::Greater => {
                return Err(EvalError::new(
                    code::TOO_MANY_PARAMS,
                    format!("too many parameters in {}", f.name),
                ));
            }
            Ordering::Equal => {}
        }
        self.custom_calls += 1;
        // ponytail: without stacker (wasm) the stack bounds the nesting;
        // 2,000 calls fit in the browser's default stack.
        let deep = cfg!(target_arch = "wasm32") && self.custom_depth >= 2_000;
        if self.custom_calls >= CUSTOM_CALL_LIMIT || deep {
            return Err(EvalError::generic(CUSTOM_LIMIT));
        }
        let mut scope = HashMap::new();
        for (p, a) in f.params.iter().zip(args) {
            scope.insert(p.to_lowercase(), self.eval(a)?);
        }
        let Some(body) = &f.body else {
            return Err(EvalError::new(
                code::GENERIC,
                format!("{} has a calculation error", f.name),
            ));
        };
        let saved = std::mem::replace(&mut self.scopes, vec![scope]);
        self.custom_depth += 1;
        let r = self.eval(body);
        self.custom_depth -= 1;
        self.scopes = saved;
        r
    }

    /// A bare name that is a Let variable or a named constant.
    pub fn local(&self, name: &str) -> Option<Value> {
        let key = name.to_lowercase();
        self.scopes
            .iter()
            .rev()
            .find_map(|s| s.get(&key))
            .cloned()
            .or_else(|| constant(name))
    }

    fn repetition(&mut self, rep: &Option<Box<Expr>>) -> Result<usize, EvalError> {
        match rep {
            None => Ok(1),
            Some(e) => {
                let v = self.eval(e)?;
                Ok(to_index(&v)?.max(0) as usize)
            }
        }
    }

    /// Runs `f` inside a fresh Let/While scope.
    pub fn scoped<T>(
        &mut self,
        f: impl FnOnce(&mut Self) -> Result<T, EvalError>,
    ) -> Result<T, EvalError> {
        self.scopes.push(HashMap::new());
        let r = f(self);
        self.scopes.pop();
        r
    }

    /// Makes `vars` (lower-cased Let names) visible.
    pub(crate) fn push_scope(&mut self, vars: HashMap<String, Value>) {
        self.scopes.push(vars);
    }

    /// Runs `f` with no Let variables visible (Evaluate).
    pub fn isolated<T>(&mut self, f: impl FnOnce(&mut Self) -> T) -> T {
        let saved = std::mem::take(&mut self.scopes);
        let r = f(self);
        self.scopes = saved;
        r
    }

    /// Evaluates `name = expr` bindings (a single one or a `[...]` list)
    /// into the innermost scope, in order.
    pub fn bind(&mut self, bindings: &Expr) -> Result<(), EvalError> {
        let list = match bindings {
            Expr::List(items) => items.as_slice(),
            one => std::slice::from_ref(one),
        };
        for b in list {
            let Expr::Binary(BinOp::Eq, target, value) = b else {
                return Err(EvalError::new(
                    code::OPERAND_EXPECTED,
                    "\"=\" expected in variable definition",
                ));
            };
            let v = self.eval(value)?;
            match &**target {
                Expr::Field {
                    table: None,
                    name,
                    rep: None,
                } => {
                    self.scopes
                        .last_mut()
                        .ok_or_else(|| EvalError::generic("Let binding outside a scope"))?
                        .insert(name.to_lowercase(), v);
                }
                Expr::Var { name, rep } => {
                    let rep = self.repetition(rep)?;
                    self.ctx.set_variable(name, rep, v);
                }
                _ => return Err(EvalError::new(code::NAME_MISSING, "variable name expected")),
            }
        }
        Ok(())
    }
}

fn temporal(v: &Value) -> bool {
    matches!(
        v.plain_ref(),
        Value::Date(_) | Value::Time(_) | Value::Timestamp(_)
    )
}

/// Base letter of common accented Latin letters, lower case.
fn base_letter(c: char) -> char {
    const FROM: &str = "àáâãäåçèéêëìíîïñòóôõöøùúûüýÿ";
    const TO: &str = "aaaaaaceeeeiiiinoooooouuuuyy";
    let l = c.to_lowercase().next().unwrap_or(c);
    FROM.chars()
        .position(|x| x == l)
        .and_then(|i| TO.chars().nth(i))
        .unwrap_or(l)
}

/// Case- and accent-insensitive key ("Straße" = "STRASSE").
fn base_key(s: &str) -> String {
    s.chars()
        .flat_map(|c| match base_letter(c) {
            'ß' => vec!['s', 's'],
            b => vec![b],
        })
        .collect()
}

/// When either side is text, values compare as text, ignoring case and
/// accents (`10 < "9"`, "é" is not after "e"); otherwise as numbers
/// (CAL-02 §2.9), and a date against a time or timestamp as CAL-15 orders
/// them.
// Not the index collation of REC-03c that CAL-02 §2.9 names: FileMaker
// gives `"æ" = "ae"` false (oracle), where every weighted index language
// expands `æ` to `ae`. Kept until the analyst settles which key the
// operators use.
pub fn compare(l: &Value, r: &Value) -> Ordering {
    let (l, r) = (l.plain_ref(), r.plain_ref());
    let text = |v: &Value| {
        matches!(
            v,
            Value::Text(_) | Value::Json { .. } | Value::Styled { .. }
        )
    };
    if text(l) || text(r) {
        return base_key(&l.to_text()).cmp(&base_key(&r.to_text()));
    }
    if temporal(l) || temporal(r) {
        return cal15::ordering(&to_cal(l), &to_cal(r), fmlocale::en_us());
    }
    num::cmp(&l.num_or_zero(), &r.num_or_zero())
}

/// Applies a binary operator; date and time operands follow CAL-15 in
/// file locale `loc`, numbers CAL-02 at precision `p`.
pub fn binary(op: BinOp, l: Value, r: Value, p: &Precision, loc: Locale) -> R {
    use BinOp::*;
    use Value::*;
    if op == Concat {
        return Ok(Text(l.to_text() + &r.to_text()));
    }
    let cal_op = match op {
        Add => Some(cal15::Op::Add),
        Sub => Some(cal15::Op::Sub),
        Eq => Some(cal15::Op::Eq),
        Ne => Some(cal15::Op::Ne),
        Lt => Some(cal15::Op::Lt),
        Le => Some(cal15::Op::Le),
        Gt => Some(cal15::Op::Gt),
        Ge => Some(cal15::Op::Ge),
        _ => None,
    };
    if let Some(op) = cal_op
        && (temporal(&l) || temporal(&r))
    {
        return from_cal(cal15::binary(op, &to_cal(&l), &to_cal(&r), loc), loc);
    }
    let (l, r) = (l.plain(), r.plain());
    let cmp = |o: fn(Ordering) -> bool| Ok(Value::bool(o(compare(&l, &r))));
    match op {
        Eq => return cmp(Ordering::is_eq),
        Ne => return cmp(Ordering::is_ne),
        Lt => return cmp(Ordering::is_lt),
        Le => return cmp(Ordering::is_le),
        Gt => return cmp(Ordering::is_gt),
        Ge => return cmp(Ordering::is_ge),
        _ => {}
    }
    // CAL-02 §2.5: no number counts as 0; with both empty the result is
    // empty ("abc" * "abc" = 0).
    let (a, b) = (l.try_num()?, r.try_num()?);
    if l.is_empty() && r.is_empty() {
        return Ok(Value::empty());
    }
    let (a, b) = (
        a.unwrap_or_else(|| num::int(0)),
        b.unwrap_or_else(|| num::int(0)),
    );
    let r = match op {
        Add => a.add(&b),
        Sub => a.sub(&b),
        Mul => a.mul(&b),
        Div => a.div(&b, p),
        Pow => a.pow(&b, p),
        Concat | And | Or | Xor | Eq | Ne | Lt | Le | Gt | Ge => {
            unreachable!("handled above or short-circuited in eval")
        }
    };
    r.map(Number).map_err(num::err)
}
