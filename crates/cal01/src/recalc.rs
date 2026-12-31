//! CAL-03: evaluation and dependencies of calculation fields.
//!
//! A pure model, independent of any file format: tables of fields (data
//! or calculation, possibly global or repeating), their records, `=`
//! relationships between tables, and the rules of CAL-03:
//! - [`references`]: the fields a formula references, custom function
//!   bodies included;
//! - [`Db::stored`]: a calculation referencing a related field, a global
//!   field or an unstored calculation is unstored, whatever its option
//!   (§2.2, SCH-03 §2.4, REC-02 §2.4); [`Db::w4`] gives the matching
//!   SCH-03 W4 storage flags;
//! - [`Db::set`]: a change recomputes the stored calculations of the
//!   record that depend on the field, in dependency order, and returns
//!   every dependent calculation (unstored ones, for a layout to redraw);
//! - [`Db::new_record`] evaluates every stored calculation once, and
//!   [`Db::define`] a new or changed one in every record (§2.1); after a
//!   creation or a change, repetitions 2… of a calculation reading a
//!   repeating field wait for their source repetition (§2.7, v1.1);
//! - [`Db::read`]: an unstored calculation is evaluated on each read;
//! - cycles (§2.5): the members of a cycle are evaluated once each, in
//!   definition order, a member not yet evaluated reading as empty;
//! - [`Db::recompute_in`]: the same recalculation on a record held
//!   elsewhere ([`Slots`], an engine's records), the model giving only
//!   the schema.
//!
//! The evaluation context (§2.6) is one record of one table; a related
//! field `occ::f` is read in the first related record (creation order),
//! and aggregates go through all of them. Occurrences are table names.
// ponytail: one occurrence per table, single `=` criterion per
// relationship, unsorted related sets; SCH-04 has the full graph.

use crate::{
    Context, CustomFunction, Expr, LocaleElements, Outcome, SyntaxError, Target, Value, eval,
    parse, parse_function,
};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};

/// A field reference as written: `name` or `table::name`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ref {
    pub table: Option<String>,
    pub name: String,
}

/// The fields `expr` references, each once, in written order: every field
/// reference, including the field parameters of `Evaluate`, `Lookup`,
/// `GetNthRecord`…, and those of the custom functions it calls, read in
/// their bodies (each function once, so recursion ends). Names inside
/// texts (`Evaluate ( "a" )`, `GetField ( "a" )`) are not references.
pub fn references(expr: &Expr, loc: &'static LocaleElements, ctx: &dyn Context) -> Vec<Ref> {
    walk(expr, loc, ctx).out
}

/// Whether `expr`, or a custom function it calls, uses `Self`.
pub fn reads_self(expr: &Expr, loc: &'static LocaleElements, ctx: &dyn Context) -> bool {
    walk(expr, loc, ctx).reads_self
}

/// Whether a function of `expr`, or of a custom function it calls, may read
/// a field in other repetitions or records than a plain reference to it:
/// with those empty, the option of §2.3 is judged by what it read (CAL-D1
/// R3).
pub fn reads_elsewhere(expr: &Expr, loc: &'static LocaleElements, ctx: &dyn Context) -> bool {
    walk(expr, loc, ctx).elsewhere
}

fn walk<'a>(expr: &Expr, loc: &'static LocaleElements, ctx: &'a dyn Context) -> Walk<'a> {
    let mut w = Walk {
        loc,
        ctx,
        seen: Vec::new(),
        out: Vec::new(),
        reads_self: false,
        elsewhere: false,
    };
    w.expr(expr);
    w
}

struct Walk<'a> {
    loc: &'static LocaleElements,
    ctx: &'a dyn Context,
    seen: Vec<String>,
    out: Vec<Ref>,
    reads_self: bool,
    elsewhere: bool,
}

impl Walk<'_> {
    fn expr(&mut self, e: &Expr) {
        match e {
            Expr::Field { table, name } => {
                let r = Ref {
                    table: table.clone(),
                    name: name.clone(),
                };
                if !self.out.contains(&r) {
                    self.out.push(r);
                }
            }
            Expr::Lit(_) | Expr::LetRef(_) | Expr::Get(_) => {}
            Expr::Var { rep, .. } => rep.iter().for_each(|r| self.expr(r)),
            Expr::Unary(_, a) => self.expr(a),
            Expr::Binary(_, a, b) => {
                self.expr(a);
                self.expr(b);
            }
            Expr::Call(name, args) => {
                self.reads_self |= *name == "Self";
                const OTHERS: [&str; 5] = [
                    "Last",
                    "Extend",
                    "GetRepetition",
                    "GetNthRecord",
                    "LookupNext",
                ];
                self.elsewhere |= (OTHERS.contains(name)
                    || crate::parse::AGGREGATES.contains(name))
                    && args.iter().any(is_field);
                args.iter().for_each(|a| self.expr(a));
            }
            Expr::Custom { name, args } => {
                // It may give the field to an aggregate.
                self.elsewhere |= args.iter().any(is_field);
                args.iter().for_each(|a| self.expr(a));
                let key = name.to_lowercase();
                if self.seen.contains(&key) {
                    return;
                }
                self.seen.push(key);
                if let Some(cf) = self.ctx.custom_function(name)
                    && let Ok(body) = parse_function(&cf.body, &cf.params, self.loc, self.ctx)
                {
                    self.expr(&body);
                }
            }
            Expr::Let(defs, body) => {
                self.defs(defs);
                self.expr(body);
            }
            Expr::While {
                init,
                cond,
                logic,
                result,
            } => {
                self.defs(init);
                self.expr(cond);
                self.defs(logic);
                self.expr(result);
            }
        }
    }

    fn defs(&mut self, defs: &[(Target, Expr)]) {
        for (t, e) in defs {
            if let Target::Var(_, Some(r)) = t {
                self.expr(r);
            }
            self.expr(e);
        }
    }
}

fn is_field(e: &Expr) -> bool {
    matches!(e, Expr::Field { .. })
}

/// A calculation field's definition.
#[derive(Clone, Debug)]
pub struct Calc {
    pub formula: String,
    pub expr: Expr,
    pub refs: Vec<Ref>,
    /// [`reads_elsewhere`].
    pub elsewhere: bool,
    /// The storage option: false for *Do not store calculation results*.
    pub store: bool,
    /// *Do not evaluate if all referenced fields are empty* (§2.3).
    pub skip_empty: bool,
    /// Listed « Non mémorisé » in *Manage Database*: the option, or a
    /// direct related reference (D04). Unlike [`Db::stored`], a global
    /// (D05) or an unstored calculation (X02) does not list it.
    pub listed_unstored: bool,
}

#[derive(Clone, Debug)]
pub struct Field {
    pub name: String,
    /// Number of repetitions, at least 1.
    pub reps: usize,
    /// *Use global storage*: one value for all records (§2.4).
    pub global: bool,
    /// `None` for a data field.
    pub calc: Option<Calc>,
    /// The number type (CAL-16 §2.2: what related `Count` reads); false
    /// unless set.
    pub number: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Table {
    pub name: String,
    pub fields: Vec<Field>,
    /// `records[record][field][repetition - 1]`, in creation order.
    pub records: Vec<Vec<Vec<Value>>>,
    /// The value of each global field, by field (empty for the others).
    pub globals: Vec<Vec<Value>>,
}

/// `left = right`, each a `(table, field)` pair.
#[derive(Clone, Debug)]
pub struct Relationship {
    pub left: (String, String),
    pub right: (String, String),
}

/// What a field definition gives.
#[derive(Clone, Copy, Debug)]
pub enum Def<'a> {
    Data,
    Calc {
        formula: &'a str,
        store: bool,
        skip_empty: bool,
    },
}

/// A refused definition.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DefineError {
    /// A new calculation referencing itself (D01).
    SelfReference,
    Syntax(SyntaxError),
}

impl DefineError {
    /// The alert (French application).
    pub fn message(&self) -> Option<&'static str> {
        match self {
            DefineError::SelfReference => Some("La rubrique indiquée est introuvable."),
            DefineError::Syntax(e) => e.message(),
        }
    }
}

/// The confirmation before turning global storage on or off (§2.4, D06):
/// OK and Annuler, Annuler being the default.
pub const GLOBAL_TOGGLE_ALERT: &str = "L'activation ou la désactivation du stockage global \
entraînera la perte de toutes les données existantes de la rubrique. Poursuivre malgré tout ?";

/// A field: (table, field) indices.
pub type Node = (usize, usize);

/// Why stored calculations are evaluated.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    Create,
    Change,
    Define,
    /// An unstored calculation read.
    Read,
}

fn same(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

fn is_empty(v: &Value, loc: &'static LocaleElements) -> bool {
    !matches!(v, Value::Invalid { .. }) && v.to_text(loc).is_empty()
}

/// Tables, relationships, custom functions and `$$` variables.
pub struct Db {
    pub tables: Vec<Table>,
    pub relationships: Vec<Relationship>,
    pub custom_functions: Vec<CustomFunction>,
    /// `$$` variables (and the `$` ones of an evaluation), by lower-cased
    /// name and repetition.
    pub vars: RefCell<HashMap<(String, i64), Value>>,
    pub loc: &'static LocaleElements,
    pub current_year: i32,
}

impl Db {
    pub fn new(loc: &'static LocaleElements) -> Db {
        Db {
            tables: Vec::new(),
            relationships: Vec::new(),
            custom_functions: Vec::new(),
            vars: RefCell::new(HashMap::new()),
            loc,
            current_year: 2026,
        }
    }

    pub fn add_table(&mut self, name: &str) -> usize {
        self.tables.push(Table {
            name: name.into(),
            ..Table::default()
        });
        self.tables.len() - 1
    }

    pub fn table(&self, name: &str) -> Option<usize> {
        self.tables.iter().position(|t| same(&t.name, name))
    }

    pub fn field(&self, t: usize, name: &str) -> Option<usize> {
        self.tables[t]
            .fields
            .iter()
            .position(|f| same(&f.name, name))
    }

    fn calc(&self, (t, f): Node) -> Option<&Calc> {
        self.tables[t].fields[f].calc.as_ref()
    }

    /// Defines a field, or changes the one of that name (§2.5). A new
    /// calculation may not reference itself (D01); a changed one may, and
    /// may close a cycle (D02, D03). A stored calculation is then evaluated
    /// in every record, with the stored calculations depending on it.
    pub fn define(
        &mut self,
        t: usize,
        name: &str,
        reps: usize,
        def: Def,
    ) -> Result<usize, DefineError> {
        let existing = self.field(t, name);
        let calc = match def {
            Def::Data => None,
            Def::Calc {
                formula,
                store,
                skip_empty,
            } => {
                let ctx = self.ctx(t, None, &[]).with_extra(name);
                let expr = parse(formula, self.loc, &ctx).map_err(DefineError::Syntax)?;
                let refs = references(&expr, self.loc, &ctx);
                let elsewhere = reads_elsewhere(&expr, self.loc, &ctx);
                let own = |r: &Ref| {
                    r.table
                        .as_deref()
                        .is_none_or(|o| same(o, &self.tables[t].name))
                };
                if existing.is_none() && refs.iter().any(|r| own(r) && same(&r.name, name)) {
                    return Err(DefineError::SelfReference);
                }
                Some(Calc {
                    formula: formula.into(),
                    expr,
                    refs,
                    elsewhere,
                    store,
                    skip_empty,
                    listed_unstored: false,
                })
            }
        };
        let field = Field {
            name: name.into(),
            reps: reps.max(1),
            global: false,
            calc,
            number: false,
        };
        let tb = &mut self.tables[t];
        let f = match existing {
            Some(f) => {
                tb.fields[f] = Field {
                    global: tb.fields[f].global,
                    number: tb.fields[f].number,
                    ..field
                };
                f
            }
            None => {
                tb.fields.push(field);
                tb.globals.push(Vec::new());
                tb.fields.len() - 1
            }
        };
        let empty = vec![Value::empty(); reps.max(1)];
        for r in &mut tb.records {
            r.resize(tb.fields.len(), Vec::new());
            r[f] = empty.clone();
        }
        tb.globals[f] = empty;
        let own = self.tables[t].name.clone();
        if let Some(c) = self.tables[t].fields[f].calc.as_mut() {
            let related = c
                .refs
                .iter()
                .any(|r| r.table.as_deref().is_some_and(|o| !same(o, &own)));
            c.listed_unstored = !c.store || related;
        }
        let order = self.stored_order(t, &self.dependents((t, f)));
        for rec in 0..self.tables[t].records.len() {
            self.recompute(t, rec, &order, Why::Define);
        }
        Ok(f)
    }

    /// Turns global storage on or off, erasing the field's data (§2.4).
    pub fn set_global(&mut self, t: usize, f: usize, on: bool) {
        let tb = &mut self.tables[t];
        tb.fields[f].global = on;
        let empty = vec![Value::empty(); tb.fields[f].reps];
        for r in &mut tb.records {
            r[f] = empty.clone();
        }
        tb.globals[f] = empty;
    }

    /// A new record: every stored calculation evaluated once (§2.1).
    pub fn new_record(&mut self, t: usize) -> usize {
        let tb = &mut self.tables[t];
        tb.records.push(
            tb.fields
                .iter()
                .map(|f| vec![Value::empty(); f.reps])
                .collect(),
        );
        let rec = tb.records.len() - 1;
        let all: Vec<Node> = (0..self.tables[t].fields.len()).map(|f| (t, f)).collect();
        let order = self.stored_order(t, &all);
        self.recompute(t, rec, &order, Why::Create);
        rec
    }

    /// Sets a data field at repetition `rep` (from 1) and commits it. A
    /// global is set for all records. When the value changes, the stored
    /// calculations of the record that depend on it are evaluated again,
    /// in order (§2.1). Returns every calculation depending on the field,
    /// in any table, in evaluation order: none when nothing changed.
    pub fn set(&mut self, t: usize, rec: usize, f: usize, rep: usize, v: Value) -> Vec<Node> {
        let tb = &mut self.tables[t];
        let slot = if tb.fields[f].global {
            &mut tb.globals[f]
        } else {
            &mut tb.records[rec][f]
        };
        match slot.get_mut(rep.wrapping_sub(1)) {
            Some(old) if *old != v => *old = v,
            _ => return Vec::new(),
        }
        let deps = self.dependents((t, f));
        let order = self.stored_order(t, &deps);
        self.recompute(t, rec, &order, Why::Change);
        deps
    }

    /// A field's value at repetition `rep` (from 1): a stored value, or an
    /// unstored calculation evaluated now (§2.2).
    pub fn read(&self, t: usize, rec: usize, f: usize, rep: usize) -> Value {
        self.value(t, Some(rec), f, rep as i64, &[])
    }

    /// All repetitions of a field.
    pub fn read_all(&self, t: usize, rec: usize, f: usize) -> Vec<Value> {
        (1..=self.tables[t].fields[f].reps)
            .map(|r| self.read(t, rec, f, r))
            .collect()
    }

    /// An expression evaluated in a record of `t` (the Data Viewer, §2.6).
    pub fn evaluate(&self, t: usize, rec: usize, src: &str) -> Outcome {
        crate::evaluate(src, self.loc, &mut self.ctx(t, Some(rec), &[]))
    }

    fn value(&self, t: usize, rec: Option<usize>, f: usize, rep: i64, pending: &[usize]) -> Value {
        let field = &self.tables[t].fields[f];
        let Some(i) = usize::try_from(rep - 1).ok().filter(|&i| i < field.reps) else {
            return Value::empty();
        };
        if field.global {
            return self.tables[t].globals[f][i].clone();
        }
        let Some(rec) = rec else {
            return Value::empty();
        };
        if field.calc.is_none() || self.stored((t, f)) {
            return self.tables[t].records[rec][f][i].clone();
        }
        self.compute(t, rec, f, rep, pending, Why::Read)
    }

    /// Evaluates a calculation at one repetition. With *Do not evaluate if
    /// all referenced fields are empty*, a formula whose references are all
    /// empty is empty (§2.3); one without any reference is evaluated.
    /// 🔸 After a change (S5) it is still evaluated, its result dropped:
    /// that reproduces `$$e` (§2.3), the moment is not established.
    fn compute(
        &self,
        t: usize,
        rec: usize,
        f: usize,
        rep: i64,
        pending: &[usize],
        why: Why,
    ) -> Value {
        let own = Own { db: self, t, rec };
        self.compute_in(t, f, rep as usize, pending, why, &own)
    }

    /// [`Db::compute`] in a record that `s` holds.
    fn compute_in<S: Slots>(
        &self,
        t: usize,
        f: usize,
        rep: usize,
        pending: &[usize],
        why: Why,
        s: &S,
    ) -> S::Value {
        let Some(c) = self.calc((t, f)) else {
            return s.empty();
        };
        let skip = c.skip_empty
            && !c.refs.is_empty()
            && c.refs
                .iter()
                .all(|r| s.field(r, rep, pending).is_some_and(|v| s.is_empty(&v)));
        if skip && why != Why::Change && !c.elsewhere {
            return s.empty();
        }
        let (out, read) = s.eval(f, rep, pending);
        if skip && !(c.elsewhere && read) {
            return s.empty();
        }
        out
    }

    /// Evaluates the stored calculations `order` in a record, in that
    /// order. Each one still to do reads as empty (cycles, §2.5). Outside
    /// a definition, a repetition > 1 not [`Db::rep_due`] keeps its value.
    fn recompute(&mut self, t: usize, rec: usize, order: &[usize], why: Why) {
        for i in 0..order.len() {
            let vals = self.recompute_one(t, order, i, why, &Own { db: self, t, rec });
            self.tables[t].records[rec][order[i]] = vals;
        }
    }

    /// [`Db::recompute`] in a record that `s` holds: the schema is this
    /// model's (its records unused), the values and the evaluation `s`'s.
    pub fn recompute_in<S: Slots>(&self, t: usize, order: &[usize], why: Why, s: &mut S) {
        for i in 0..order.len() {
            let vals = self.recompute_one(t, order, i, why, s);
            s.hold(order[i], vals);
        }
    }

    /// The repetitions of `order[i]`, the calculations from `i` on still
    /// to do.
    fn recompute_one<S: Slots>(
        &self,
        t: usize,
        order: &[usize],
        i: usize,
        why: Why,
        s: &S,
    ) -> Vec<S::Value> {
        let (f, pending) = (order[i], &order[i..]);
        (1..=self.tables[t].fields[f].reps)
            .map(|rep| {
                if why == Why::Define || rep == 1 || self.rep_due(t, f, rep, pending, s) {
                    self.compute_in(t, f, rep, pending, why, s)
                } else {
                    s.held(f, rep)
                }
            })
            .collect()
    }

    /// §2.7 (v1.1): after a creation or a change, repetition `rep` > 1 of a
    /// stored calculation is computed when it already holds a value, when
    /// it reads no repeating field of its record, or when one of those
    /// holds a value at `rep` (X01, X03). Otherwise it stays empty.
    // ponytail: "computed" is judged by emptiness, no per-repetition flag;
    // a repetition computed as empty is redone only once a source holds a
    // value at `rep`. Add a flag if a vector needs the difference.
    fn rep_due<S: Slots>(&self, t: usize, f: usize, rep: usize, pending: &[usize], s: &S) -> bool {
        if !s.is_empty(&s.held(f, rep)) {
            return true;
        }
        let Some(c) = self.calc((t, f)) else {
            return false;
        };
        let mut repeating = c
            .refs
            .iter()
            .filter(|r| {
                self.resolve(t, r)
                    .is_some_and(|(x, g)| x == t && self.tables[x].fields[g].reps > 1)
            })
            .peekable();
        repeating.peek().is_none()
            || repeating.any(|r| s.field(r, rep, pending).is_some_and(|v| !s.is_empty(&v)))
    }

    /// The stored calculations of `t` among `nodes`, in evaluation order.
    pub fn stored_order(&self, t: usize, nodes: &[Node]) -> Vec<usize> {
        self.order()
            .into_iter()
            .filter(|n| n.0 == t && nodes.contains(n) && self.stored(*n))
            .map(|n| n.1)
            .collect()
    }

    /// Whether a calculation is stored: its option, unless it references
    /// a related field, a global field or an unstored calculation (§2.2).
    /// A cycle does not make its members unstored.
    pub fn stored(&self, n: Node) -> bool {
        self.calc(n).is_some()
            && self.all_reached(n, |m, c| {
                let fd = &self.tables[m.0].fields[m.1];
                m.0 == n.0 && !(fd.global && m != n) && c.is_none_or(|c| c.store)
            })
    }

    /// Whether `ok` holds for `n` and all it references, directly or
    /// through calculations of its table. (A loop: a chain of calculations
    /// may be as long as the table has fields.)
    fn all_reached(&self, n: Node, ok: impl Fn(Node, Option<&Calc>) -> bool) -> bool {
        let (mut todo, mut seen) = (vec![n], HashSet::from([n]));
        while let Some(m) = todo.pop() {
            let c = self.calc(m);
            if !ok(m, c) {
                return false;
            }
            let refs = c.filter(|_| m.0 == n.0).into_iter().flat_map(|c| &c.refs);
            let refs = refs.filter_map(|r| self.resolve(m.0, r));
            todo.extend(refs.filter(|r| seen.insert(*r)));
        }
        true
    }

    /// The SCH-03 W4 storage flags the rules give: `0001` global; for a
    /// calculation, `0002` not stored ([`Db::stored`], transitively, X02)
    /// and `0008` when it reads no field of its record except calculations
    /// that have `0008` themselves (🔸 SCH-03 §2.4: `1+1`, related counts,
    /// calculations of those). Index bits and `0004` are not modelled.
    pub fn w4(&self, n: Node) -> u16 {
        let fd = &self.tables[n.0].fields[n.1];
        let mut w = u16::from(fd.global);
        if fd.calc.is_some() {
            if !self.stored(n) {
                w |= 0x0002;
            }
            if self.all_reached(n, |m, c| m.0 != n.0 || c.is_some()) {
                w |= 0x0008;
            }
        }
        w
    }

    /// The field a reference names from table `t`.
    fn resolve(&self, t: usize, r: &Ref) -> Option<Node> {
        let x = match &r.table {
            Some(o) => self.table(o)?,
            None => t,
        };
        Some((x, self.field(x, &r.name)?))
    }

    /// The fields a calculation depends on: its references and, for a
    /// related field, the match fields of the relationship, which decide
    /// the related records (R5: changing `a` changes `rel::v`).
    pub fn deps(&self, (t, f): Node) -> Vec<Node> {
        let Some(c) = self.calc((t, f)) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for r in &c.refs {
            let Some(n) = self.resolve(t, r) else {
                continue;
            };
            if n.0 != t
                && let Some((own, theirs)) = self.link(t, n.0)
            {
                out.push((t, own));
                out.push((n.0, theirs));
            }
            out.push(n);
        }
        out
    }

    /// Every calculation depending, directly or through other
    /// calculations, on `n` (and `n` itself if a calculation), in
    /// evaluation order.
    pub fn dependents(&self, n: Node) -> Vec<Node> {
        let calcs = self.calcs();
        let mut set = vec![n];
        // ponytail: fixpoint over all calculations, O(n²); fine for schemas.
        loop {
            let before = set.len();
            for &c in &calcs {
                if !set.contains(&c) && self.deps(c).iter().any(|d| set.contains(d)) {
                    set.push(c);
                }
            }
            if set.len() == before {
                break;
            }
        }
        self.order()
            .into_iter()
            .filter(|c| set.contains(c))
            .collect()
    }

    fn calcs(&self) -> Vec<Node> {
        (0..self.tables.len())
            .flat_map(|t| (0..self.tables[t].fields.len()).map(move |f| (t, f)))
            .filter(|&n| self.calc(n).is_some())
            .collect()
    }

    /// Every calculation, each after the ones it depends on. The members
    /// of a cycle come together, in definition order (§2.5).
    pub fn order(&self) -> Vec<Node> {
        self.groups().concat()
    }

    /// [`Db::order`], the members of each cycle in a group of their own.
    pub fn groups(&self) -> Vec<Vec<Node>> {
        let mut tj = Tarjan {
            db: self,
            index: HashMap::new(),
            low: HashMap::new(),
            stack: Vec::new(),
            out: Vec::new(),
        };
        for n in self.calcs() {
            if !tj.index.contains_key(&n) {
                tj.visit(n);
            }
        }
        tj.out
    }

    /// The relationship between `t` and `x`: (match field of `t`, of `x`).
    fn link(&self, t: usize, x: usize) -> Option<(usize, usize)> {
        let side = |(tb, f): &(String, String)| {
            let i = self.table(tb)?;
            Some((i, self.field(i, f)?))
        };
        self.relationships.iter().find_map(|r| {
            let (l, rt) = (side(&r.left)?, side(&r.right)?);
            match (l.0, rt.0) {
                (a, b) if a == t && b == x => Some((l.1, rt.1)),
                (a, b) if a == x && b == t => Some((rt.1, l.1)),
                _ => None,
            }
        })
    }

    /// The records of `x` related to record `rec` of `t`, in creation
    /// order (§2.6): those whose match field equals the record's. An
    /// empty match value matches nothing.
    pub fn related(&self, t: usize, rec: usize, x: usize) -> Vec<usize> {
        let Some((own, theirs)) = self.link(t, x) else {
            return Vec::new();
        };
        let key = self.read(t, rec, own, 1).to_text(self.loc);
        if key.is_empty() {
            return Vec::new();
        }
        (0..self.tables[x].records.len())
            .filter(|&r| self.read(x, r, theirs, 1).to_text(self.loc) == key)
            .collect()
    }

    fn ctx<'a>(&'a self, t: usize, rec: Option<usize>, pending: &'a [usize]) -> RecordCtx<'a> {
        RecordCtx {
            db: self,
            t,
            rec,
            rep: 1,
            pending,
            read: Cell::new(false),
            extra: None,
        }
    }
}

/// One record of a table whose schema a [`Db`] models, held elsewhere
/// (an engine's records): [`Db::recompute_in`] applies the rules of this
/// module to it. Fields are the model's indices in that table; `pending`
/// are the stored calculations of the record still to evaluate, which
/// read as empty (cycles, §2.5).
pub trait Slots {
    type Value;
    /// What reference `r` reads in repetition `rep` of a calculation of
    /// the record (§2.7); `None` when it names no field.
    fn field(&self, r: &Ref, rep: usize, pending: &[usize]) -> Option<Self::Value>;
    /// Calculation `f` evaluated at repetition `rep`: its result, or the
    /// value a failed formula holds (CAL-04 §2.5); and whether it read a
    /// value that is not empty.
    fn eval(&self, f: usize, rep: usize, pending: &[usize]) -> (Self::Value, bool);
    /// The value field `f` holds at repetition `rep`.
    fn held(&self, f: usize, rep: usize) -> Self::Value;
    /// Stores the repetitions of calculation `f`.
    fn hold(&mut self, f: usize, values: Vec<Self::Value>);
    fn is_empty(&self, v: &Self::Value) -> bool;
    fn empty(&self) -> Self::Value;
}

/// A record of the model itself.
struct Own<'a> {
    db: &'a Db,
    t: usize,
    rec: usize,
}

impl Own<'_> {
    fn ctx<'p>(&'p self, rep: usize, pending: &'p [usize]) -> RecordCtx<'p> {
        let mut ctx = self.db.ctx(self.t, Some(self.rec), pending);
        ctx.rep = rep as i64;
        ctx
    }
}

impl Slots for Own<'_> {
    type Value = Value;
    fn field(&self, r: &Ref, rep: usize, pending: &[usize]) -> Option<Value> {
        self.ctx(rep, pending)
            .field(r.table.as_deref(), &r.name)
            .ok()
    }
    fn eval(&self, f: usize, rep: usize, pending: &[usize]) -> (Value, bool) {
        let Some(c) = self.db.calc((self.t, f)) else {
            return (Value::empty(), false);
        };
        let mut ctx = self.ctx(rep, pending);
        let out = eval(&c.expr, self.db.loc, &mut ctx);
        // CAL-04 §2.5: a failed formula holds `?`.
        let failed = Value::Invalid {
            temporal: false,
            text: None,
        };
        (out.result.unwrap_or(failed), ctx.read.get())
    }
    fn held(&self, f: usize, rep: usize) -> Value {
        self.db.tables[self.t].records[self.rec][f][rep - 1].clone()
    }
    /// Unused: [`Db::recompute`] stores the values itself.
    fn hold(&mut self, _: usize, _: Vec<Value>) {}
    fn is_empty(&self, v: &Value) -> bool {
        is_empty(v, self.db.loc)
    }
    fn empty(&self) -> Value {
        Value::empty()
    }
}

struct Tarjan<'d> {
    db: &'d Db,
    index: HashMap<Node, usize>,
    low: HashMap<Node, usize>,
    stack: Vec<Node>,
    out: Vec<Vec<Node>>,
}

impl Tarjan<'_> {
    fn enter(&mut self, v: Node) -> (Node, std::vec::IntoIter<Node>) {
        let i = self.index.len();
        self.index.insert(v, i);
        self.low.insert(v, i);
        self.stack.push(v);
        (v, self.db.deps(v).into_iter())
    }

    /// `v` and all it reaches. (A loop, as [`Db::all_reached`].)
    fn visit(&mut self, v: Node) {
        let mut open = vec![self.enter(v)];
        while let Some((v, deps)) = open.last_mut() {
            let v = *v;
            let low = match deps.next() {
                Some(w) if self.db.calc(w).is_none() => continue,
                Some(w) if !self.index.contains_key(&w) => {
                    open.push(self.enter(w));
                    continue;
                }
                Some(w) if self.stack.contains(&w) => (v, self.index[&w]),
                Some(_) => continue,
                None => {
                    open.pop();
                    if self.low[&v] == self.index[&v] {
                        let pos = self.stack.iter().rposition(|x| *x == v).unwrap_or(0);
                        let mut comp = self.stack.split_off(pos);
                        comp.sort_unstable();
                        self.out.push(comp);
                    }
                    match open.last() {
                        Some((up, _)) => (*up, self.low[&v]),
                        None => continue,
                    }
                }
            };
            if let Some(l) = self.low.get_mut(&low.0) {
                *l = (*l).min(low.1);
            }
        }
    }
}

/// The context of one record of one table (§2.6), at one repetition of
/// the calculation being evaluated (§2.7).
struct RecordCtx<'a> {
    db: &'a Db,
    t: usize,
    /// `None` while parsing: fields resolve, values are empty.
    rec: Option<usize>,
    rep: i64,
    /// Stored calculations of this record not yet evaluated: empty.
    pending: &'a [usize],
    /// Whether a field that is not empty was read.
    read: Cell<bool>,
    /// A field being created, resolved (as empty) to detect D01.
    extra: Option<&'a str>,
}

impl<'a> RecordCtx<'a> {
    fn with_extra(mut self, name: &'a str) -> Self {
        self.extra = Some(name);
        self
    }

    fn own(&self, table: Option<&str>) -> bool {
        table.is_none_or(|o| same(o, &self.db.tables[self.t].name))
    }

    /// The table and record a qualified name reads: a related one is its
    /// first related record.
    fn target(&self, table: Option<&str>) -> Result<(usize, Option<usize>), u32> {
        if self.own(table) {
            return Ok((self.t, self.rec));
        }
        let x = table.and_then(|o| self.db.table(o)).ok_or(106u32)?;
        let rec = self
            .rec
            .and_then(|r| self.db.related(self.t, r, x).first().copied());
        Ok((x, rec))
    }

    fn lookup(
        &self,
        table: Option<&str>,
        name: &str,
    ) -> Result<Option<(usize, Option<usize>, usize)>, u32> {
        let (x, rec) = self.target(table)?;
        match self.db.field(x, name) {
            Some(f) => Ok(Some((x, rec, f))),
            None if x == self.t && self.extra.is_some_and(|e| same(e, name)) => Ok(None),
            None => Err(102),
        }
    }

    fn at(&self, x: usize, rec: Option<usize>, f: usize, rep: i64) -> Value {
        if x == self.t && rec == self.rec && self.pending.contains(&f) {
            return Value::empty();
        }
        let v = self.db.value(x, rec, f, rep, &[]);
        self.read.set(self.read.get() || !is_empty(&v, self.db.loc));
        v
    }
}

impl Context for RecordCtx<'_> {
    /// For repetition i of a calculation: a repeating field at i, any other
    /// only at 1, empty beyond (§2.7).
    fn field(&self, table: Option<&str>, name: &str) -> Result<Value, u32> {
        let Some((x, rec, f)) = self.lookup(table, name)? else {
            return Ok(Value::empty());
        };
        if self.db.tables[x].fields[f].reps == 1 && self.rep != 1 {
            return Ok(Value::empty());
        }
        Ok(self.at(x, rec, f, self.rep))
    }
    fn field_rep(&self, table: Option<&str>, name: &str, rep: i64) -> Result<Value, u32> {
        Ok(match self.lookup(table, name)? {
            Some((x, rec, f)) => self.at(x, rec, f, rep),
            None => Value::empty(),
        })
    }
    fn repetitions(&self, table: Option<&str>, name: &str) -> usize {
        match self.lookup(table, name) {
            Ok(Some((x, _, f))) => self.db.tables[x].fields[f].reps,
            _ => 1,
        }
    }
    fn variable(&self, name: &str, rep: i64) -> Value {
        self.db
            .vars
            .borrow()
            .get(&(name.to_lowercase(), rep))
            .cloned()
            .unwrap_or_else(Value::empty)
    }
    fn set_variable(&mut self, name: &str, rep: i64, value: Value) {
        self.db
            .vars
            .borrow_mut()
            .insert((name.to_lowercase(), rep), value);
    }
    fn get(&self, param: &str) -> Value {
        let n = |i: i64| Value::number(cal02::Number::from_i64(i));
        match param {
            "CalculationRepetitionNumber" => n(self.rep),
            "RecordNumber" => self.rec.map_or_else(Value::empty, |r| n(r as i64 + 1)),
            // 🔸 The model has no record ids: creation order, from 1.
            "RecordID" => self.rec.map_or_else(Value::empty, |r| n(r as i64 + 1)),
            _ => crate::get_default(param),
        }
    }
    fn custom_function(&self, name: &str) -> Option<CustomFunction> {
        self.db
            .custom_functions
            .iter()
            .find(|c| same(&c.name, name))
            .cloned()
    }
    fn current_year(&self) -> i32 {
        self.db.current_year
    }
    fn is_number_field(&self, table: Option<&str>, name: &str) -> bool {
        matches!(self.lookup(table, name), Ok(Some((x, _, f))) if self.db.tables[x].fields[f].number)
    }
    fn is_related(&self, table: &str) -> bool {
        !self.own(Some(table))
            && self
                .db
                .table(table)
                .is_some_and(|x| self.db.link(self.t, x).is_some())
    }
    fn record_count(&self, table: Option<&str>) -> Result<usize, u32> {
        if self.own(table) {
            return Ok(self.db.tables[self.t].records.len());
        }
        let x = table.and_then(|o| self.db.table(o)).ok_or(106u32)?;
        Ok(self.rec.map_or(0, |r| self.db.related(self.t, r, x).len()))
    }
    fn record_field(
        &self,
        table: Option<&str>,
        name: &str,
        n: usize,
        rep: i64,
    ) -> Result<Value, u32> {
        let (x, recs) = if self.own(table) {
            (self.t, (0..self.db.tables[self.t].records.len()).collect())
        } else {
            let x = table.and_then(|o| self.db.table(o)).ok_or(106u32)?;
            (
                x,
                self.rec
                    .map_or_else(Vec::new, |r| self.db.related(self.t, r, x)),
            )
        };
        let f = self.db.field(x, name).ok_or(102u32)?;
        let rec = n.checked_sub(1).and_then(|i| recs.get(i).copied());
        Ok(rec.map_or_else(Value::empty, |r| self.at(x, Some(r), f, rep)))
    }
}
