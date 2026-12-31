//! Stored calculation fields (CAL-03): which calculations keep their
//! result in the record, and their recalculation, by the rules of
//! [`cal01::recalc`] applied to the engine's records through
//! [`cal01::recalc::Slots`].
//!
//! Each table gets a model of its schema (a [`cal01::recalc::Db`] without
//! records): its fields, with the references of each calculation, and one
//! table per other occurrence a calculation names, so that a related
//! reference makes it unstored (§2.2). The model decides what is stored,
//! the dependencies, the order, cycles and repetitions; the engine
//! evaluates and keeps the values (as text, in [`crate::Record::values`],
//! as the file stores them).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError};

use cal01::recalc::{self, Node, Ref, Slots, Why};
use calc::Value;
use fmp12::schema::{DataType, FieldKind};

use crate::{Database, RecordContext, Scope, rep_key, repetitions, split_rep_key, values_print};

/// The recalculation models of a database's tables, built when first
/// needed. A schema change loads a new [`Database`], with none.
#[derive(Default)]
pub struct Recalc(Mutex<HashMap<u32, Arc<Plan>>>);

impl Clone for Recalc {
    fn clone(&self) -> Self {
        Recalc(Mutex::new(self.lock().clone()))
    }
}

impl std::fmt::Debug for Recalc {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Recalc")
    }
}

impl Recalc {
    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<u32, Arc<Plan>>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// An auto-enter calculation or a lookup.
pub(crate) struct Auto {
    pub id: u32,
    /// The fields the calculation reads, and the record's own among them.
    pub refs: Vec<Ref>,
    /// [`calc::parser::reads_elsewhere`].
    pub elsewhere: bool,
    pub reads: Vec<u32>,
    /// Whether the field is emptied when all that its calculation reads
    /// becomes empty (SCH-03 v1.5 §2.9). 🔸 Not observed, so not done, when
    /// it reads a related or a summary field, or `Self`.
    pub empties: bool,
    /// Whether the calculation uses `Self`.
    pub reads_self: bool,
    /// The lookup's match fields.
    pub keys: Vec<u32>,
}

/// One table's model.
pub(crate) struct Plan {
    /// Table 0: the table's fields, in the engine's order; then one table
    /// per other occurrence its calculations name.
    model: Mutex<recalc::Db>,
    /// Engine field id of each field of table 0.
    ids: Vec<u32>,
    /// The calculations whose result each record keeps.
    stored: HashSet<u32>,
    /// Every stored calculation, in evaluation order (a new record).
    all: Vec<usize>,
    /// Position of each calculation in the evaluation order.
    rank: HashMap<usize, usize>,
    /// The fields with an auto-enter calculation or a lookup, each after
    /// those it reads.
    pub(crate) auto: Vec<Auto>,
    /// The stored calculations depending on a field, by field.
    deps: Mutex<HashMap<usize, Vec<usize>>>,
    /// By field, [`Database::skip_refs`].
    skip: HashMap<u32, (Arc<[Ref]>, bool)>,
    /// By field, [`Database::circle`] and [`Database::later`].
    later: HashMap<u32, (u32, Vec<u32>)>,
    /// By field, [`Database::only_data`], and [`Database::only_records`].
    steady: Mutex<HashMap<u32, (bool, bool)>>,
}

/// [`crate::Record::calc_basis`] of a record read from a file: FileMaker
/// stored its results.
pub const FROM_FILE: u64 = 0;

/// The name of table 0 in a model: no occurrence's.
const OWN: &str = "\u{1}";

impl Plan {
    fn build(db: &Database, table: u32) -> Plan {
        // (Built again after a change of the schema.)
        crate::once::forget();
        let loc = fmlocale::en_us();
        let mut m = recalc::Db::new(loc);
        m.add_table(OWN);
        let Some(t) = db.table(table) else {
            return Plan::from(m, Vec::new());
        };
        let custom = |n: &str| {
            let f = db.custom_functions.by_name.get(&n.to_lowercase())?;
            Some((f.params.clone(), f.formula.clone()))
        };
        // The calculation's own occurrence is its record.
        let own = |o: &str, f: &crate::Field| {
            db.to_named(o)
                .is_some_and(|x| x.id == f.context || (f.context == 0 && x.base_table == table))
        };
        let mut auto: Vec<Auto> = Vec::new();
        // 🔸 (Nor does a global field take one, as `Database::auto_value`.)
        for f in (t.fields.iter()).filter(|f| f.kind == FieldKind::Normal && !f.def.global()) {
            let lookup = f.def.lookup().and_then(|l| db.lookup_keys(&l));
            if f.auto_calc.is_none() && lookup.is_none() {
                continue;
            }
            let refs = f
                .auto_calc
                .as_ref()
                .map(|s| calc::parser::references(s, &custom));
            let refs: Vec<Ref> = (refs.into_iter().flatten())
                .map(|(table, name)| Ref { table, name })
                .collect();
            let mine = refs
                .iter()
                .filter(|r| r.table.as_deref().is_none_or(|o| own(o, f)));
            let mine: Vec<_> = mine.filter_map(|r| t.field_by_name(&r.name)).collect();
            let reads_self = |s: &String| calc::parser::reads_self(s, &custom);
            let reads_self = f.auto_calc.as_ref().is_some_and(reads_self);
            let elsewhere = |s: &String| calc::parser::reads_elsewhere(s, &custom);
            auto.push(Auto {
                id: f.id,
                reads_self,
                elsewhere: f.auto_calc.as_ref().is_some_and(elsewhere),
                empties: mine.len() == refs.len()
                    && mine.iter().all(|f| f.kind != FieldKind::Summary)
                    && !reads_self,
                reads: mine.iter().map(|f| f.id).collect(),
                refs,
                keys: lookup.unwrap_or_default(),
            });
        }
        // Related references: occurrence → field names.
        let mut related: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for f in &t.fields {
            let calc = f.calc.as_ref().filter(|_| f.kind == FieldKind::Calculated);
            let calc = calc.map(|src| {
                let refs = calc::parser::references(src, &custom)
                    .into_iter()
                    .map(|(to, name)| {
                        let to = to.filter(|o| !own(o, f));
                        if let Some(o) = &to {
                            related.entry(o.clone()).or_default().push(name.clone());
                        }
                        Ref { table: to, name }
                    })
                    .collect();
                recalc::Calc {
                    formula: String::new(),
                    // The engine evaluates the formula itself.
                    expr: cal01::Expr::Lit(cal01::Value::empty()),
                    refs,
                    elsewhere: calc::parser::reads_elsewhere(src, &custom),
                    store: f.def.stored(),
                    skip_empty: f.def.store_options().skip_if_refs_empty(),
                    listed_unstored: false,
                }
            });
            m.tables[0].fields.push(recalc::Field {
                name: f.name.clone(),
                reps: repetitions(f) as usize,
                // ponytail: a summary field is modelled as a global one:
                // a calculation reading it is unstored, as in FileMaker.
                global: f.def.global() || f.kind == FieldKind::Summary,
                calc,
                number: f.data_type == DataType::Number,
            });
        }
        for (o, names) in related {
            let x = m.add_table(&o);
            for name in names {
                m.tables[x].fields.push(recalc::Field {
                    name,
                    reps: 1,
                    global: false,
                    calc: None,
                    number: false,
                });
            }
        }
        let plan = Plan::from(m, t.fields.iter().map(|f| f.id).collect());
        Plan {
            auto: in_order(auto),
            ..plan
        }
    }

    fn from(m: recalc::Db, ids: Vec<u32>) -> Plan {
        let held = |n: Node| m.stored(n) && !m.tables[0].fields[n.1].global;
        let stored = (0..ids.len())
            .filter(|&i| held((0, i)))
            .map(|i| ids[i])
            .collect();
        let skips = |c: &&recalc::Calc| c.skip_empty && !c.refs.is_empty();
        let skip = (0..ids.len()).filter_map(|i| {
            let c = m.tables[0].fields[i].calc.as_ref().filter(skips)?;
            Some((ids[i], (c.refs.as_slice().into(), c.elsewhere)))
        });
        let skip = skip.collect();
        let groups = m.groups();
        let own = groups.iter().filter(|g| g.len() > 1 && g[0].0 == 0);
        let later = own.flat_map(|g| (0..g.len()).map(move |i| (g[0].1, g[i].1, &g[i + 1..])));
        let later = later.map(|(c, f, g)| (ids[f], (ids[c], g.iter().map(|n| ids[n.1]).collect())));
        let later = later.collect();
        let rank = groups
            .concat()
            .into_iter()
            .filter(|n| n.0 == 0)
            .enumerate()
            .map(|(r, n)| (n.1, r))
            .collect();
        let every: Vec<Node> = (0..ids.len()).map(|i| (0, i)).collect();
        let all = m.stored_order(0, &every);
        let all = all.into_iter().filter(|&i| held((0, i))).collect();
        Plan {
            model: Mutex::new(m),
            ids,
            stored,
            all,
            rank,
            auto: Vec::new(),
            deps: Mutex::new(HashMap::new()),
            skip,
            later,
            steady: Mutex::new(HashMap::new()),
        }
    }

    /// The stored calculations depending on any of `fields` (engine ids),
    /// in evaluation order.
    fn order(&self, fields: impl IntoIterator<Item = u32>) -> Vec<usize> {
        let mut cache = self.deps.lock().unwrap_or_else(PoisonError::into_inner);
        let mut out: Vec<usize> = Vec::new();
        for id in fields {
            let Some(i) = self.ids.iter().position(|x| *x == id) else {
                continue;
            };
            let deps = cache.entry(i).or_insert_with(|| {
                let m = self.model.lock().unwrap_or_else(PoisonError::into_inner);
                let order = m.stored_order(0, &m.dependents((0, i)));
                order
                    .into_iter()
                    .filter(|c| self.stored.contains(&self.ids[*c]))
                    .collect()
            });
            out.extend(deps.iter().copied());
        }
        out.sort_by_key(|c| self.rank.get(c).copied().unwrap_or(usize::MAX));
        out.dedup();
        out
    }
}

/// `all` with each after those that fill a field it reads (in a circle,
/// wherever it is entered first).
fn in_order(all: Vec<Auto>) -> Vec<Auto> {
    fn visit(i: usize, all: &[Auto], out: &mut Vec<usize>, seen: &mut HashSet<usize>) {
        if seen.insert(i) {
            for k in all[i].reads.iter().chain(&all[i].keys) {
                if let Some(j) = all.iter().position(|a| a.id == *k) {
                    calc::with_stack(|| visit(j, all, out, seen));
                }
            }
            out.push(i);
        }
    }
    let (mut order, mut seen) = (Vec::new(), HashSet::new());
    for i in 0..all.len() {
        visit(i, &all, &mut order, &mut seen);
    }
    let mut all: Vec<Option<Auto>> = all.into_iter().map(Some).collect();
    order.into_iter().filter_map(|i| all[i].take()).collect()
}

/// A record of the engine, as the model's rules see it.
struct Rec<'a> {
    db: &'a mut Database,
    ids: &'a [u32],
    table: u32,
    record: usize,
}

impl Rec<'_> {
    fn ctx(&self, to: u32, rep: usize, pending: &[usize]) -> RecordContext<'_, 'static> {
        let scope = Scope::default();
        let mut ctx = RecordContext::new(self.db, self.table, to, Some(self.record), &scope, None);
        ctx.rep = rep as u32;
        ctx.pending = pending.iter().map(|i| self.ids[*i]).collect();
        ctx.of_field = true;
        ctx
    }

    fn field(&self, f: usize) -> Option<&crate::Field> {
        self.db.table(self.table)?.field(self.ids[f])
    }
}

impl Slots for Rec<'_> {
    type Value = Value;

    fn field(&self, r: &Ref, rep: usize, pending: &[usize]) -> Option<Value> {
        use calc::Context;
        self.ctx(0, rep, pending)
            .field(r.table.as_deref(), &r.name, 0)
            .ok()
    }

    fn eval(&self, f: usize, rep: usize, pending: &[usize]) -> (Value, bool) {
        let Some((src, to, dt)) = self
            .field(f)
            .and_then(|x| Some((x.calc.as_ref()?, x.context, x.data_type)))
        else {
            return (Value::empty(), false);
        };
        let mut ctx = self.ctx(to, rep, pending);
        // CAL-04 §2.5: a failed formula holds `?`.
        let v = calc::evaluate(src, &mut ctx)
            .map(|v| crate::calc_result(v, dt, &self.db.locale))
            .unwrap_or_else(|_| Value::text("?"));
        (v, ctx.read)
    }

    fn held(&self, f: usize, rep: usize) -> Value {
        self.db
            .raw_value(self.table, self.record, self.ids[f], rep as u32)
    }

    fn hold(&mut self, f: usize, values: Vec<Value>) {
        let id = self.ids[f];
        for (i, v) in values.iter().enumerate() {
            let text = self.db.store_value(self.table, id, v);
            let key = rep_key(id, i as u32 + 1);
            if let Some(r) = self
                .db
                .tables
                .iter_mut()
                .find(|t| t.id == self.table)
                .and_then(|t| t.records.get_mut(self.record))
            {
                if text.is_empty() {
                    r.values.remove(&key);
                } else {
                    r.values.insert(key, text);
                }
            }
            // CAL-11: a styled result keeps its runs (APP-11 §2.4).
            self.db.keep_styles(self.table, self.record, key, v);
        }
    }

    fn is_empty(&self, v: &Value) -> bool {
        v.is_empty()
    }

    fn empty(&self) -> Value {
        Value::empty()
    }
}

impl Database {
    /// The model of `table`, built on first use.
    pub(crate) fn plan(&self, table: u32) -> Arc<Plan> {
        let mut plans = self.recalc.lock();
        plans
            .entry(table)
            .or_insert_with(|| Arc::new(Plan::build(self, table)))
            .clone()
    }

    /// The fields calculation `field` references when it has « Ne pas
    /// évaluer si toutes les rubriques référencées sont vides » (W5 `0020`):
    /// with every one of them empty it has no value, in every context
    /// (REC-02 v1.3 §2.4, K01–K06; the stored ones are `cal01::recalc`'s).
    /// Related ones are read from the calculation's own occurrence, as when
    /// it is evaluated. And whether it reads them elsewhere too
    /// ([`calc::parser::reads_elsewhere`]).
    pub(crate) fn skip_refs(&self, table: u32, field: u32) -> (Arc<[Ref]>, bool) {
        let known = self.plan(table).skip.get(&field).cloned();
        known.unwrap_or_else(|| (Arc::new([]), false))
    }

    /// The calculations of its circle evaluated after calculation `field`
    /// (CAL-03 §2.5): they read as empty from it, once the circle did come
    /// back to itself: a formula may name another on the record before, or
    /// in one case only. (`field` itself: [`Database::once`], for each
    /// repetition.)
    pub(crate) fn later(&self, table: u32, field: u32) -> Vec<u32> {
        let db = std::ptr::from_ref(self) as usize;
        let plan = self.plan(table);
        let own = plan.later.get(&field);
        own.filter(|(c, _)| crate::once::ordered((db, table, *c)))
            .map(|(_, later)| later.clone())
            .unwrap_or_default()
    }

    /// The first of the calculations of its table that calculation `field`
    /// names and that name it, directly or not, when there are any.
    pub(crate) fn circle(&self, table: u32, field: u32) -> Option<u32> {
        self.plan(table).later.get(&field).map(|x| x.0)
    }

    /// Whether a record keeps results (`Some`), and whether they are
    /// those of its values (`Some(true)`, see [`crate::Record::calc_basis`]).
    fn kept(&self, table: u32, record: usize) -> Option<bool> {
        let r = self.table(table)?.records.get(record)?;
        let basis = r.calc_basis?;
        Some(basis == FROM_FILE || basis == values_print(&r.values))
    }

    /// Whether record `record` keeps the result of calculation `field`
    /// (read, not evaluated: CAL-03 §2.2).
    pub(crate) fn holds(&self, table: u32, record: usize, field: u32) -> bool {
        self.kept(table, record) == Some(true) && self.is_stored(table, field)
    }

    /// Whether records keep the results of calculation `field`.
    pub(crate) fn is_stored(&self, table: u32, field: u32) -> bool {
        self.plan(table).stored.contains(&field)
    }

    /// Whether the values of `field` change only when a record or a global
    /// of this file does ([`Database::data_stamp`]), or the active portal
    /// row: neither with the clock, a variable or a window, nor with who
    /// reads (an account that sees everything).
    pub(crate) fn steady(&self, table: u32, field: u32) -> bool {
        self.full_access() && self.reads(table, field).0
    }

    /// Whether calculation `field` reads the values of records alone, and no
    /// summary: on a record it is the same in every found set, until a
    /// record is written.
    pub(crate) fn only_records(&self, table: u32, field: u32) -> bool {
        self.reads(table, field).1
    }

    fn reads(&self, table: u32, field: u32) -> (bool, bool) {
        let plan = self.plan(table);
        let lock = || plan.steady.lock().unwrap_or_else(PoisonError::into_inner);
        let known = lock().get(&field).copied();
        known.unwrap_or_else(|| {
            let mut seen = HashSet::new();
            let data = self.only_data(table, field, &mut seen);
            let field_of = |(t, f): &(u32, u32)| self.table(*t)?.field(*f);
            let summary = |k| field_of(k).is_none_or(|f| f.kind == FieldKind::Summary);
            let v = (data, data && !seen.iter().any(summary));
            lock().insert(field, v);
            v
        })
    }

    /// Whether `field` is a calculation worked out when it is read, which
    /// may read another file's table.
    // ponytail: one that reads the clock or a variable in a file that shows
    // others counts too; tell them apart if deletions are refused for it.
    pub(crate) fn reads_further(&self, table: u32, field: u32) -> bool {
        let f = self.table(table).and_then(|t| t.field(field));
        f.is_some_and(|f| f.calc.is_some())
            && !self.alone()
            && !self.is_stored(table, field)
            && !self.only_data(table, field, &mut HashSet::new())
    }

    /// (On a stack that grows: a chain of calculations may be long.)
    fn only_data(&self, table: u32, field: u32, seen: &mut HashSet<(u32, u32)>) -> bool {
        calc::with_stack(|| self.only_data_in(table, field, seen))
    }

    fn only_data_in(&self, table: u32, field: u32, seen: &mut HashSet<(u32, u32)>) -> bool {
        if fmp12::graph::external_source(table).is_some() {
            return false;
        }
        let Some(f) = self.table(table).and_then(|t| t.field(field)) else {
            return false;
        };
        if !seen.insert((table, field)) {
            return true;
        }
        if let Some(s) = f.def.summary() {
            let of = [Some(s.field), f.def.summary_second()];
            return (of.into_iter().flatten()).all(|f| self.only_data(table, f, seen));
        }
        let Some(src) = &f.calc else {
            return f.kind == FieldKind::Normal;
        };
        let Some(refs) = calc::parser::steady_references(src) else {
            return false;
        };
        refs.iter().all(|(to, name)| {
            let to = match to {
                None => f.context,
                Some(o) => match self.to_named(o) {
                    Some(o) => o.id,
                    None => return false,
                },
            };
            let of = match to == f.context {
                true => self.table(table),
                false => self.table_of(to),
            };
            let Some(of) = of.and_then(|t| Some((t.id, t.field_by_name(name)?.id))) else {
                return false;
            };
            // The relationships followed: their criteria and sorts.
            let hops = match to == f.context {
                true => Vec::new(),
                false => match self.path(f.context, to) {
                    Some(hops) => hops,
                    None => return false,
                },
            };
            hops.iter().all(|h| {
                let r = &self.relationships[h.2];
                let side = |to: u32, fields: Vec<u32>, seen: &mut HashSet<(u32, u32)>| {
                    self.table_of(to)
                        .is_some_and(|t| fields.iter().all(|f| self.only_data(t.id, *f, seen)))
                };
                let keys =
                    (r.predicates.iter()).filter(|p| p.op != fmp12::graph::JoinOp::Cartesian);
                let left = keys.clone().map(|p| p.left_field);
                let left = left.chain(r.left_sort.iter().map(|k| k.field)).collect();
                let right = keys.map(|p| p.right_field);
                let right = right.chain(r.right_sort.iter().map(|k| k.field)).collect();
                side(r.left, left, seen) && side(r.right, right, seen)
            }) && self.only_data(of.0, of.1, seen)
        })
    }

    /// Evaluates the stored calculations `order` of a record, which from
    /// now on keeps their results.
    fn run(&mut self, plan: &Plan, table: u32, record: usize, order: &[usize], why: Why) {
        // Never what the account sees: the results are the file's.
        let _file = crate::access::ForFile::enter();
        let basis = |db: &mut Self, b: fn(&crate::Record) -> u64| {
            if let Some(r) = db
                .tables
                .iter_mut()
                .find(|t| t.id == table)
                .and_then(|t| t.records.get_mut(record))
            {
                r.calc_basis = Some(b(r));
            }
        };
        // Meanwhile its results are read as they are (a cycle evaluated
        // on read would not end).
        basis(self, |_| FROM_FILE);
        if !order.is_empty() {
            let m = plan.model.lock().unwrap_or_else(PoisonError::into_inner);
            let mut rec = Rec {
                db: self,
                ids: &plan.ids,
                table,
                record,
            };
            m.recompute_in(0, order, why, &mut rec);
        }
        basis(self, |r| values_print(&r.values));
    }

    /// The value keys `keys` of a record changed: the stored calculations
    /// depending on them are evaluated again, in order (CAL-03 §2.1); all
    /// of them when the record changed otherwise since. A record that
    /// keeps no results (built in code) has nothing to do.
    pub(crate) fn recalc(&mut self, table: u32, record: usize, keys: &[u32]) {
        let Some(current) = self.kept(table, record) else {
            return;
        };
        if keys.is_empty() {
            return;
        }
        let plan = self.plan(table);
        if plan.stored.is_empty() {
            return;
        }
        if !current {
            return self.run(&plan, table, record, &plan.all, Why::Change);
        }
        let order = plan.order(keys.iter().map(|k| split_rep_key(*k).0));
        self.run(&plan, table, record, &order, Why::Change);
    }

    /// The stored calculations of `table` depending on any of `fields`
    /// (field ids): `Get ( ModifiedFields )` lists them with the fields
    /// (CAL-33 v1.2 §2.3).
    pub fn stored_dependents(&self, table: u32, fields: &[u32]) -> Vec<u32> {
        let plan = self.plan(table);
        plan.order(fields.iter().copied())
            .into_iter()
            .map(|i| plan.ids[i])
            .collect()
    }

    /// A new record: every stored calculation evaluated once (§2.1); from
    /// now on the record keeps their results.
    pub(crate) fn settle(&mut self, table: u32, record: usize) {
        let plan = self.plan(table);
        self.run(&plan, table, record, &plan.all, Why::Create);
    }

    /// Calculations `fields` of `table` were defined or changed: they and
    /// the stored calculations depending on them are evaluated in every
    /// record that keeps results (§2.1).
    pub(crate) fn redefine(&mut self, table: u32, fields: &[u32]) {
        if fields.is_empty() {
            return;
        }
        let plan = self.plan(table);
        let order = plan.order(fields.iter().copied());
        let n = self.table(table).map_or(0, |t| t.records.len());
        for record in 0..n {
            match self.kept(table, record) {
                Some(true) => self.run(&plan, table, record, &order, Why::Define),
                Some(false) => self.run(&plan, table, record, &plan.all, Why::Define),
                None => {}
            }
        }
    }
}

/// The keys whose value differs between two states of a record.
pub(crate) fn changed_keys(
    before: &BTreeMap<u32, String>,
    after: &BTreeMap<u32, String>,
) -> Vec<u32> {
    let empty = String::new();
    let mut keys: Vec<u32> = after
        .iter()
        .filter(|(k, v)| before.get(k).unwrap_or(&empty) != *v)
        .map(|(k, _)| *k)
        .collect();
    keys.extend(
        before
            .iter()
            .filter(|(k, v)| !v.is_empty() && !after.contains_key(k))
            .map(|(k, _)| *k),
    );
    keys
}
