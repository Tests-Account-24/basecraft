//! Custom function calls on an explicit work stack (SCH-07 §2.5).
//!
//! A chain of 49 999 nested calls must not need a large native stack, so a
//! call and the expressions a function body is usually made of — operators,
//! `If`, `Case`, `Choose`, `Let` on Let names, further calls — run here as
//! a loop over a heap stack of [`Task`]s, the result passing in `val`.
//! Every other expression goes through the recursive [`Eval::eval`], so a
//! call nested inside one of those (`Abs ( cfR ( n ) )`) starts a loop of
//! its own: native stack is spent only per such construct, not per level.
//! A tail call (`1C`) is one more level like any other: the limit counts
//! it (SCH-07 Q17).
//!
//! Each step does what [`Eval::node`] and [`Eval::eval`] do for its node:
//! the same order of evaluation, the same early returns (a continuation
//! that would have returned sets `val` and pushes nothing), the same
//! recorded codes.

use super::{Eval, R, catchable, fatal};
use crate::parse::{BinOp, Expr, Target, UnOp};
use crate::{MAX_CUSTOM_DEPTH, UNCATCHABLE, Value};
use cal02::Number;
use std::cmp::Ordering;
use std::collections::HashMap;
use std::rc::Rc;

/// A parsed custom function.
#[derive(Debug)]
pub(crate) struct Body {
    /// Lower-cased parameter names.
    params: Vec<String>,
    expr: Expr,
    /// The lower-cased names of the functions its formula calls.
    calls: Vec<String>,
}

impl Body {
    pub(crate) fn new(params: &[String], expr: Expr) -> Body {
        let mut calls = Vec::new();
        callees(&expr, &mut calls);
        Body {
            params: params.iter().map(|p| p.to_lowercase()).collect(),
            expr,
            calls,
        }
    }
}

/// The lower-cased names of the custom functions `e` calls.
fn callees(e: &Expr, out: &mut Vec<String>) {
    let mut go = |e: &Expr| callees(e, out);
    match e {
        Expr::Lit(_) | Expr::Field { .. } | Expr::LetRef(_) | Expr::Get(_) => {}
        Expr::Var { rep, .. } => rep.iter().for_each(|e| go(e)),
        Expr::Unary(_, a) => go(a),
        Expr::Binary(_, a, b) => {
            go(a);
            go(b);
        }
        Expr::Call(_, args) => args.iter().for_each(go),
        Expr::Custom { name, args } => {
            args.iter().for_each(go);
            out.push(name.to_lowercase());
        }
        Expr::Let(defs, body) => {
            defs_callees(defs, out);
            callees(body, out);
        }
        Expr::While {
            init,
            cond,
            logic,
            result,
        } => {
            defs_callees(init, out);
            defs_callees(logic, out);
            callees(cond, out);
            callees(result, out);
        }
    }
}

fn defs_callees(defs: &[(Target, Expr)], out: &mut Vec<String>) {
    for (t, e) in defs {
        if let Target::Var(_, Some(rep)) = t {
            callees(rep, out);
        }
        callees(e, out);
    }
}

/// What is left to do, top of the stack first.
enum Task<'e> {
    /// Evaluate an expression into `val`.
    Eval(&'e Expr),
    /// [`Eval::eval`]'s recording of `val`'s code.
    Record,
    Unary(UnOp),
    /// The left operand is in `val`: evaluate the right one.
    Right(BinOp, &'e Expr),
    /// Both operands are evaluated, the right one in `val`.
    Apply(BinOp, R),
    /// `and` / `or` with the first test in `val`.
    And(&'e Expr),
    Or(&'e Expr),
    /// The second test of `and` / `or` is in `val`.
    Test,
    /// `If`, its test in `val`.
    If(&'e [Expr]),
    /// `Case`, the test at this index in `val`.
    Case(&'e [Expr], usize),
    /// `Choose`, its index in `val`.
    Choose(&'e [Expr]),
    /// `Let`: definition `i` is in `val`; names from `mark` are its own.
    Def {
        defs: &'e [(Target, Expr)],
        body: &'e Expr,
        i: usize,
        mark: usize,
    },
    /// The end of a `Let`: its names go.
    LetEnd(usize),
    /// A call: argument `i` is in `val`; the earlier ones are `bound`.
    Arg {
        body: &'e Body,
        args: &'e [Expr],
        i: usize,
        bound: Vec<(String, R)>,
    },
    /// The end of a call: the caller's scope comes back.
    Return {
        mark: usize,
        frame: usize,
    },
}

/// The functions a call may reach: what [`Eval::body`] gave for each,
/// by lower-cased name.
type Held = HashMap<String, Result<Rc<Body>, u32>>;

impl Eval<'_> {
    /// Evaluates the custom function call `root` (SCH-07 §4): the arguments
    /// in the caller's scope, bound to the parameters in order (an error
    /// value like any value), then the formula in a scope of its own. The
    /// [`MAX_CUSTOM_DEPTH`]th nested call fails the whole expression.
    pub(super) fn run(&mut self, root: &Expr) -> R {
        let held = self.reachable(root);
        let mut todo = vec![Task::Eval(root)];
        let mut val: R = Ok(Value::empty());
        while let Some(t) = todo.pop() {
            self.step(t, &mut todo, &mut val, &held);
        }
        val
    }

    /// The functions `root` may call, directly or not, parsed up front so
    /// that the tasks can borrow them.
    fn reachable(&mut self, root: &Expr) -> Held {
        let mut held = Held::new();
        let mut queue = Vec::new();
        callees(root, &mut queue);
        while let Some(name) = queue.pop() {
            if held.contains_key(&name) {
                continue;
            }
            let b = self.body(&name);
            if let Ok(b) = &b {
                queue.extend(b.calls.iter().cloned());
            }
            held.insert(name, b);
        }
        held
    }

    fn step<'e>(&mut self, t: Task<'e>, todo: &mut Vec<Task<'e>>, val: &mut R, held: &'e Held) {
        match t {
            Task::Eval(e) => self.start(e, todo, val, held),
            Task::Record => {
                if let Err(c) = *val
                    && c != 0
                    && !fatal(c)
                {
                    self.recorded.get_or_insert(c);
                }
            }
            Task::Unary(op) => {
                let v = std::mem::replace(val, Ok(Value::empty()));
                let zero = Value::number(Number::zero());
                *val = match op {
                    UnOp::Neg => v.and_then(|v| self.arith(&zero, BinOp::Sub, &v)),
                    UnOp::Pos => v.and_then(|v| self.arith(&zero, BinOp::Add, &v)),
                    UnOp::Not => self.truth_r(v).map(|t| Value::boolean(!t)),
                };
            }
            Task::Right(op, b) => {
                let a = std::mem::replace(val, Ok(Value::empty()));
                todo.push(Task::Apply(op, a));
                todo.push(Task::Eval(b));
            }
            Task::Apply(op, a) => {
                let b = std::mem::replace(val, Ok(Value::empty()));
                *val = self.binary(op, a, b);
            }
            Task::And(b) | Task::Or(b) => {
                let and = matches!(t, Task::And(_));
                match self.truth_r(std::mem::replace(val, Ok(Value::empty()))) {
                    Err(c) => *val = Err(c),
                    Ok(x) if x != and => *val = Ok(Value::boolean(x)),
                    Ok(_) => {
                        todo.push(Task::Test);
                        todo.push(Task::Eval(b));
                    }
                }
            }
            Task::Test => {
                let v = std::mem::replace(val, Ok(Value::empty()));
                *val = self.truth_r(v).map(Value::boolean);
            }
            Task::If(args) => match self.truth_r(std::mem::replace(val, Ok(Value::empty()))) {
                Err(c) => *val = Err(c),
                Ok(true) => todo.push(Task::Eval(&args[1])),
                Ok(false) => match args.get(2) {
                    Some(e) => todo.push(Task::Eval(e)),
                    None => *val = Ok(Value::empty()),
                },
            },
            Task::Case(args, i) => match self.truth_r(std::mem::replace(val, Ok(Value::empty()))) {
                Err(c) => *val = Err(c),
                Ok(true) => todo.push(Task::Eval(&args[i + 1])),
                Ok(false) => case_from(args, i + 2, todo, val),
            },
            Task::Choose(args) => {
                let i = std::mem::replace(val, Ok(Value::empty())).and_then(|v| self.int(&v));
                match i {
                    Err(c) => *val = Err(c),
                    Ok(i) => match usize::try_from(i).ok().and_then(|i| args.get(i + 1)) {
                        Some(e) => todo.push(Task::Eval(e)),
                        None => *val = Ok(Value::empty()),
                    },
                }
            }
            Task::Def {
                defs,
                body,
                i,
                mark,
            } => match catchable(std::mem::replace(val, Ok(Value::empty()))) {
                Err(c) => *val = Err(c),
                Ok(v) => {
                    if let Target::Local(n) = &defs[i].0 {
                        match self.lets[mark..].iter().rposition(|(k, _)| k == n) {
                            Some(j) => self.lets[mark + j].1 = v,
                            None => self.lets.push((n.clone(), v)),
                        }
                    }
                    match defs.get(i + 1) {
                        Some((_, e)) => {
                            todo.push(Task::Def {
                                defs,
                                body,
                                i: i + 1,
                                mark,
                            });
                            todo.push(Task::Eval(e));
                        }
                        None => todo.push(Task::Eval(body)),
                    }
                }
            },
            Task::LetEnd(mark) => self.lets.truncate(mark),
            Task::Arg {
                body,
                args,
                i,
                mut bound,
            } => match catchable(std::mem::replace(val, Ok(Value::empty()))) {
                Err(c) => *val = Err(c),
                Ok(v) => {
                    bound.push((body.params[i].clone(), v));
                    match args.get(i + 1) {
                        Some(e) => {
                            todo.push(Task::Arg {
                                body,
                                args,
                                i: i + 1,
                                bound,
                            });
                            todo.push(Task::Eval(e));
                        }
                        None => self.enter(body, args, bound, todo),
                    }
                }
            },
            Task::Return { mark, frame } => {
                self.cf_depth -= 1;
                self.frame = frame;
                self.field_params.retain(|(m, ..)| *m < mark);
                self.lets.truncate(mark);
            }
        }
    }

    /// The first step of evaluating `e`.
    fn start<'e>(&mut self, e: &'e Expr, todo: &mut Vec<Task<'e>>, val: &mut R, held: &'e Held) {
        let local_defs = |defs: &[(Target, Expr)]| {
            !defs.is_empty() && defs.iter().all(|(t, _)| matches!(t, Target::Local(_)))
        };
        match e {
            Expr::Unary(op, a) => {
                todo.extend([Task::Record, Task::Unary(*op), Task::Eval(a)]);
            }
            Expr::Binary(op, a, b) => {
                let next = match op {
                    BinOp::And => Task::And(b),
                    BinOp::Or => Task::Or(b),
                    _ => Task::Right(*op, b),
                };
                todo.extend([Task::Record, next, Task::Eval(a)]);
            }
            Expr::Call("If", args) if args.len() >= 2 => {
                todo.extend([Task::Record, Task::If(args), Task::Eval(&args[0])]);
            }
            Expr::Call("Case", args) => {
                todo.push(Task::Record);
                case_from(args, 0, todo, val);
            }
            Expr::Call("Choose", args) if !args.is_empty() => {
                todo.extend([Task::Record, Task::Choose(args), Task::Eval(&args[0])]);
            }
            Expr::Let(defs, body) if local_defs(defs) => {
                let mark = self.lets.len();
                todo.extend([
                    Task::Record,
                    Task::LetEnd(mark),
                    Task::Def {
                        defs,
                        body,
                        i: 0,
                        mark,
                    },
                    Task::Eval(&defs[0].1),
                ]);
            }
            Expr::Custom { name, args } => {
                todo.push(Task::Record);
                let body = match held.get(&name.to_lowercase()) {
                    Some(Ok(b)) => b,
                    Some(Err(c)) => {
                        *val = Err(*c);
                        return;
                    }
                    // Not reachable from the root: cannot happen.
                    None => {
                        *val = Err(1208);
                        return;
                    }
                };
                *val = match args.len().cmp(&body.params.len()) {
                    Ordering::Less => Err(1201),
                    Ordering::Greater => Err(1202),
                    // The 50 000th nested call fails (SCH-07 §2.5).
                    Ordering::Equal if self.cf_depth + 1 >= MAX_CUSTOM_DEPTH => Err(UNCATCHABLE),
                    Ordering::Equal => {
                        match args.first() {
                            None => self.enter(body, args, Vec::new(), todo),
                            Some(a) => {
                                todo.push(Task::Arg {
                                    body,
                                    args,
                                    i: 0,
                                    bound: Vec::with_capacity(args.len()),
                                });
                                todo.push(Task::Eval(a));
                            }
                        }
                        return;
                    }
                };
            }
            _ => *val = self.eval(e),
        }
    }

    /// Binds the arguments and evaluates the formula in its own scope.
    /// A parameter given a bare field is also bound to that field.
    fn enter<'e>(
        &mut self,
        body: &'e Body,
        args: &[Expr],
        bound: Vec<(String, R)>,
        todo: &mut Vec<Task<'e>>,
    ) {
        let (mark, frame) = (self.lets.len(), self.frame);
        for (p, a) in body.params.iter().zip(args) {
            if matches!(a, Expr::Field { .. }) {
                self.field_params.push((mark, p.clone(), a.clone()));
            }
        }
        self.lets.extend(bound);
        self.frame = mark;
        self.cf_depth += 1;
        todo.push(Task::Return { mark, frame });
        todo.push(Task::Eval(&body.expr));
    }
}

/// `Case` from the test at `i`: the next test, else the default, else empty.
fn case_from<'e>(args: &'e [Expr], i: usize, todo: &mut Vec<Task<'e>>, val: &mut R) {
    if i + 1 < args.len() {
        todo.push(Task::Case(args, i));
        todo.push(Task::Eval(&args[i]));
    } else {
        match args.get(i) {
            Some(e) => todo.push(Task::Eval(e)),
            None => *val = Ok(Value::empty()),
        }
    }
}
